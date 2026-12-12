<script setup lang="ts">
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { gatewayApi, modelTagsApi } from '@/api'
import type { CatalogModelDto } from '@/api'
import AuthShell from '@/components/layout/AuthShell.vue'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { CopyButton, LoadingOverlay } from '@/lib/components'
import { FilterBar, PageHeader, SearchInput } from '@/lib/components'
import { PricingModeBadge } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { MobileCard, MobileCardField, MobileCardList, ModelIcon, PagerBar } from '@/lib/components'
import { COL, MODEL_STICKY_CLS as LIB_MODEL_STICKY_CLS } from '@/lib/columns'
import { UptimeBars } from '@/lib/components'
import { Button } from '@/components/ui/button'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Card,
  CardContent,
} from '@/components/ui/card'
import {
  Empty,
  EmptyContent,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Badge } from '@/components/ui/badge'
import { TablePanelSkeleton } from '@/lib/components'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatLatency, formatThroughputTps } from '@/lib/format'
import { formatUsd } from '@/lib/money'
import { StackTable } from '@/lib/components'

/**
 * 门户「模型目录」(GERMANIUM_V1 D5,业主令③)。
 *
 * 数据源改吃**自有目录面** `/api/v1/catalog/models`:价格 / 倍率 / 可用率 / 成功率
 * 是平台经营事实,不得塞进 OpenAI 方言的官方四字段信封(ADR-GE5);两面同一集合
 * 由同一条可服务性谓词保证(V140/V16,判据 = `contract.rs::germanium_catalog_*`)。
 *
 * **HOLMIUM_V1 D6(第六十五次业主令⑥)**:按模型名称/价格排序功能**整链退役**
 * (令原文「删除按模型名称、价格等的排序功能以及相关的底层支持」)。表头回归
 * 纯标签,顺序 = 服务端自然序;防回潮防线 = `models-no-sort.spec.ts`。
 *
 * **UNBISEPTIUM D6(WO-126 令⑥)**:列重构 —— 模型名称、计价模式、输入/M、
 * 输出/M、缓存读取/M、延迟、吞吐量(Token/S)、状态;类型与可用率两列退役
 * (类型过滤器随列同撤),价格**仅显最终价**(原价/划线与双行制退役);
 * 延迟/吞吐 = 服务端 rollup 聚合出数(`catalog.rs::catalog_latency_stats`,
 * 迁移 158;窗口 = `catalog_window_hours`(UNTRITRIUM 批4 小时化))。per_request 行:按次最终价入
 * 输入/M 列位(计价模式徽章辨义),输出/缓存列「—」。
 */
// BERKELIUM_V1 D7(令⑥):Uptime 随目录行内嵌 —— 单一数据源、同帧到达
// (`m.uptime`;134次令⑨:随 window_hours 同窗,≤48h 小时桶 / >48h 日桶),
// 零第二请求、零滚动懒挂。

/** 窗口词 = grain 感知(令⑨:出参 window_hours + grain 单源,前端零回落) */
function uptimeWindowText(u: CatalogModelDto['uptime']): string | undefined {
  if (!u) return undefined
  return u.grain === 'hour'
    ? t('models.uptimeWindowHours', { n: u.window_hours })
    : t('models.uptimeWindowDays', { n: u.window_hours })
}
// UNTRIPENTIUM_V1(133次令⑤):目录指标时间窗**可选**(默认近 3 小时 = 服务端
// 设置键 `catalog_window_hours` 缺省)。`windowHours = null` = 未选择(不落参,
// 随服务端缺省);选择后按请求落参并重取;选中态展示恒 = 出参 `window_hours`
// (服务端单源,与 windowLabel 同源,禁前端第二份真值)。
const WINDOW_OPTIONS = [1, 3, 6, 12, 24, 72, 168] as const
const windowHours = ref<number | null>(null)
// BERKELIUM_V1 D8(令⑦):arrayKey 声明载荷数组 ⇒ `phase` 四相位可判(骨架/空态互斥)。
// UNTRIENNIUM_V1 令⑪根修:取数闭包补传 `window_hours` —— 旧闭包只带 signal,
// 切窗只是同 URL 重取服务端缺省窗(筛选器摆设的根因)。
const catalogHandle = useAsyncData(signal => gatewayApi.catalogModels({ window_hours: windowHours.value ?? undefined, signal }), { arrayKey: 'data' })
const models = computed(() => catalogHandle.data.value?.data ?? [])
/** 公共标签库(启用项;候选集唯一来源;失败回落目录并集)。 */
const tagHandle = useAsyncData(signal => modelTagsApi.publicList(signal))

const effectiveWindow = computed(() => windowHours.value ?? catalogHandle.data.value?.window_hours ?? 3)
const windowOptions = computed(() =>
  [...new Set<number>([...WINDOW_OPTIONS, effectiveWindow.value])].sort((a, b) => a - b),
)
function windowOptionLabel(hours: number): string {
  return hours >= 48 && hours % 24 === 0
    ? t('models.statsWindow', { days: hours / 24 })
    : t('models.statsWindowHours', { hours })
}
watch(windowHours, () => { void catalogHandle.run() })
// NOBELIUM_V1 D5/D6(令③):列表形态只由 StackTable 容器宽决定(46rem);
// 视口媒体查询决定「渲染哪套列表」= 双尺,已退役。

const query = defineModel<string>('query', { default: '' })

// UNQUADNILIUM_V1 令⑦:目录筛选 = 厂商(vendor_key)+ 类型(model_tier);'' = 全部
// (reka Select 'all' 哨兵,UsageAdminPage 同范式)。类型闭集 = normal/test/free,
// 词面复用 virtualModels.tier* 既有键(零额外新键)。
const filterVendor = ref('')
const filterType = ref('')
const filterModality = ref('')
const filterTag = ref('')
const vendorOptions = computed(() => {
  const seen = new Map<string, string>()
  for (const m of models.value) {
    if (m.vendor_key && !seen.has(m.vendor_key)) seen.set(m.vendor_key, m.vendor_display_name || m.vendor_key)
  }
  // 顺序 = 服务端自然序(零客户端排序;models-no-sort 镜像判据)
  return [...seen].map(([key, label]) => ({ key, label }))
})
const typeOptions = computed(() => [
  { value: 'normal', label: t('virtualModels.tierNormal') },
  { value: 'test', label: t('virtualModels.tierTest') },
  { value: 'free', label: t('virtualModels.tierFree') },
])
// WO-164 令⑤⑥:模态/标签 facet = 目录数据派生(零硬编码第二份)
const modalityOptions = computed(() => {
  const seen = new Set<string>()
  for (const m of models.value) {
    for (const v of [...(m.input_modalities ?? []), ...(m.output_modalities ?? [])]) seen.add(v)
  }
  return [...seen].sort()
})
const tagOptions = computed(() => {
  const lib = (tagHandle.data.value ?? []).map(tag => tag.name)
  if (lib.length) return lib
  const seen = new Set<string>()
  for (const m of models.value) for (const tag of m.tags ?? []) seen.add(tag)
  return [...seen].sort()
})

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  // HOLMIUM_V1 D6(令⑥):排序整链退役 —— 目录顺序 = 服务端自然序(零客户端排序)。
  return models.value.filter((m) => {
    if (q && !m.name.toLowerCase().includes(q)) return false
    if (filterVendor.value && m.vendor_key !== filterVendor.value) return false
    if (filterType.value && m.model_tier !== filterType.value) return false
    if (filterModality.value && ![...(m.input_modalities ?? []), ...(m.output_modalities ?? [])].includes(filterModality.value)) return false
    if (filterTag.value && !(m.tags ?? []).includes(filterTag.value)) return false
    return true
  })
})

/**
 * UNQUADNILIUM_V1 令⑦:模型列 = 行首 sticky 列。WO-141 令①:改用 `lib/columns.ts`
 * 的**响应式** sticky 档(@min-stack: 起粘)—— 页面自有非响应式版让窄屏也 sticky,
 * 与容器宽判据(46rem)脱钩,是横滚/错位观感的成因之一。
 */
const MODEL_STICKY_CLS = LIB_MODEL_STICKY_CLS

// UNTRITRIUM 批4(令⑫a):窗口说明 = 服务端 window_hours 单源;≥48 整日换「天」档
// 文案(2160 小时不忍读),其余恒小时档。
const windowLabel = computed(() => {
  const hours = catalogHandle.data.value?.window_hours ?? 0
  return hours >= 48 && hours % 24 === 0
    ? t('models.statsWindow', { days: hours / 24 })
    : t('models.statsWindowHours', { hours })
})



/**
 * AMERICIUM D11(令⑩):目录**客户端分页** + UptimeBars 视口懒挂。
 * 目录端点无分页参数(一次返回全量),长列表若全量渲染 = 每行一枚 unovis 实例;
 * 分页把首屏图表数封顶在 24,配合 `defer` 让视口外零引擎挂载。
 */
const page = ref(1)
const pageSize = ref(24)
const total = computed(() => filtered.value.length)
const paged = computed(() => {
  const start = (page.value - 1) * pageSize.value
  return filtered.value.slice(start, start + pageSize.value)
})
watch([query, pageSize, filterVendor, filterType, filterModality, filterTag], () => { page.value = 1 })

// UNQUADUNIUM_V1 令⑦:行尾「更多」菜单退役 —— 复制模型名称(id)的按钮直接放在
// 模型名称指标内(CopyButton 工厂:计时器随作用域停、Copy⇄Check 变形、吐司单源)。

// NOBELIUM_V1 D5/D6:移动卡五段式映射随 MobileListCard 一并退役 ——
// 窄屏统一由 StackTable 卡片档承载(N1 行型契约),本页零第二套字段映射。
</script>

<template>
  <!-- EINSTEINIUM_V1 D4(第九十六次令④):模型目录 = 顶层公共路由,自渲公共壳
       (与关于/图鉴/市场观测同构);匿名可达,登录用户同一路径落公共壳。 -->
  <AuthShell wide brand-to="/">
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('nav.models')"
    />

    <Card>
      <CardContent class="relative flex flex-col gap-4">
        <!-- 板块内工具栏:筛选只服务本模型目录表,不放到页面级。 -->
        <FilterBar>
      <!-- WO-141 令⑪:时间窗筛选器与厂商/类型同排;说明行只留窗口词文本。 -->
      <Select
        :model-value="String(effectiveWindow)"
        @update:model-value="(v: unknown) => { windowHours = Number(v) }"
      >
        <SelectTrigger
          class="w-full sm:w-28 text-xs"
          data-testid="models-window-select"
          :aria-label="windowLabel"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem
            v-for="h in windowOptions"
            :key="h"
            :value="String(h)"
          >
            {{ windowOptionLabel(h) }}
          </SelectItem>
        </SelectContent>
      </Select>
      <Select
        :model-value="filterVendor === '' ? 'all' : filterVendor"
        @update:model-value="(v: unknown) => { filterVendor = v === 'all' ? '' : String(v) }"
      >
        <SelectTrigger
          class="w-full sm:w-32 text-xs"
          data-testid="models-vendor-filter"
          :aria-label="t('models.filterVendor')"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="all">{{ t('models.filterAllVendors') }}</SelectItem>
          <SelectItem
            v-for="v in vendorOptions"
            :key="v.key"
            :value="v.key"
          >
            <span class="flex items-center gap-2">
              <ModelIcon :model-vendor-key="v.key" size="size-4" />
              <span>{{ v.label }}</span>
            </span>
          </SelectItem>
        </SelectContent>
      </Select>
      <Select
        :model-value="filterType === '' ? 'all' : filterType"
        @update:model-value="(v: unknown) => { filterType = v === 'all' ? '' : String(v) }"
      >
        <SelectTrigger
          class="w-full sm:w-32 text-xs"
          data-testid="models-type-filter"
          :aria-label="t('models.filterType')"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="all">{{ t('models.filterAllTypes') }}</SelectItem>
          <SelectItem
            v-for="opt in typeOptions"
            :key="opt.value"
            :value="opt.value"
          >
            {{ opt.label }}
          </SelectItem>
        </SelectContent>
      </Select>
      <Select
        :model-value="filterModality === '' ? 'all' : filterModality"
        @update:model-value="(v: unknown) => { filterModality = v === 'all' ? '' : String(v) }"
      >
        <SelectTrigger
          class="w-full sm:w-32 text-xs"
          data-testid="models-modality-filter"
          :aria-label="t('models.filterModality')"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="all">{{ t('models.filterModality') }}</SelectItem>
          <SelectItem
            v-for="m in modalityOptions"
            :key="m"
            :value="m"
          >
            {{ m }}
          </SelectItem>
        </SelectContent>
      </Select>
      <Select
        :model-value="filterTag === '' ? 'all' : filterTag"
        @update:model-value="(v: unknown) => { filterTag = v === 'all' ? '' : String(v) }"
      >
        <SelectTrigger
          class="w-full sm:w-32 text-xs"
          data-testid="models-tag-filter"
          :aria-label="t('models.filterTag')"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="all">{{ t('models.filterTag') }}</SelectItem>
          <SelectItem
            v-for="tag in tagOptions"
            :key="tag"
            :value="tag"
          >
            {{ tag }}
          </SelectItem>
        </SelectContent>
      </Select>
      <SearchInput
        v-model="query"
        :placeholder="t('common.search')"
        testid="models-search"
        width="w-full sm:w-56"
      />
        </FilterBar>
        <!-- V175(SELENIUM_V1 R5):取数窗口/口径说明是表级事实,唯一落点 =
             表级说明行;表头一律单行(曾挂列级副题,同表两种表头高度)。
             说明行自带 v-if,置于四相位链之外(不参与互斥)。 -->
        <!-- BERKELIUM_V1 D8(令⑦):四相位互斥链 —— 骨架仅 loading;不得与空态同屏
             (旧形态骨架与 `models.length===0` 空态是两条独立 v-if,首载必然同屏)。 -->
        <TablePanelSkeleton
          v-if="catalogHandle.phase.value === 'loading'"
          bare
          :gap="4"
          :rows="pageSize"
          row-height="two-line"
          :toolbar="false"
          :pager="false"
        />
        <Empty
          v-else-if="catalogHandle.phase.value === 'error'"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <Empty
          v-else-if="catalogHandle.phase.value === 'empty' || filtered.length === 0"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <!-- ZINC_V1 D4（令⑤；审计 ZN-18）：空态**分因** —— 旧形态两种完全不同的
                 处境共用一句「暂无可用模型」，业主只能猜（本轮令⑤ 的原话就是猜「是不是
                 没有上游对接」）。分因后「无注册」给去向，「筛选无命中」给清除动作。 -->
            <EmptyTitle>{{ models.length === 0 ? t('models.emptyNoModels') : t('models.emptyFiltered') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent v-if="models.length === 0">
            <p class="text-xs text-muted-foreground">
            </p>
            <Button
              as-child
              variant="outline"
              size="sm"
            >
              <RouterLink
                to="/ecosystem"
                data-testid="models-empty-producer"
              >
                {{ t('models.emptyGoProviders') }}
              </RouterLink>
            </Button>
          </EmptyContent>
        </Empty>
        <div v-else>
        <!-- WO-141 令①:去 wide-scroll —— 目录仅 8 列,旧 1760px 表宽下限
             (REQUEST_LEDGER_MIN_PX,对标调用记录 11 列)套在本页 = 间距被拉大、
             桌面必横滚。去后列宽 = 档位基宽按内容水线收缩,指标排布紧凑。 -->
        <StackTable>
          <template #mobile>
            <MobileCardList :rows="paged">
              <MobileCard
                v-for="m in paged"
                :key="m.id"
                :title="m.name"
                data-testid="models-mobile-row"
              >
                <template #leading>
                  <ModelIcon class="mt-0.5 shrink-0" :name="m.name" :label="m.name" size="size-4" />
                </template>
                <template #badge>
                  <PricingModeBadge :mode="m.pricing_mode" />
                </template>
                <div v-if="m.tags?.length" class="mb-2 flex flex-wrap gap-1">
                  <Badge v-for="tag in m.tags.slice(0, 6)" :key="tag" variant="secondary" class="px-1.5 py-0 text-xs">{{ tag }}</Badge>
                  <span v-if="m.tags.length > 6" class="text-xs text-muted-foreground">+{{ m.tags.length - 6 }}</span>
                </div>
                <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                  <MobileCardField :label="t('models.columnStatus')" span="full">
                    <UptimeBars
                      :buckets="m.uptime?.buckets ?? []"
                      :summary="m.uptime?.summary ?? null"
                      :window-text="uptimeWindowText(m.uptime)"
                      :slots="24"
                      :window-start="m.uptime?.window_start ?? null"
                      :window-end="m.uptime?.window_end ?? null"
                      size="sm"
                    />
                  </MobileCardField>
                  <MobileCardField :label="t('virtualModels.columnInputPrice')" mono>
                    {{ formatUsd(m.pricing_mode === 'per_request' ? (m.price_per_request ?? 0) : m.input_price) }}
                  </MobileCardField>
                  <MobileCardField :label="t('virtualModels.columnOutputPrice')" mono>
                    {{ m.pricing_mode === 'per_request' ? EMPTY_VALUE : formatUsd(m.output_price) }}
                  </MobileCardField>
                  <MobileCardField :label="t('virtualModels.columnCachePrice')" mono>
                    {{ m.pricing_mode === 'per_request' ? EMPTY_VALUE : formatUsd(m.cache_price) }}
                  </MobileCardField>
                  <MobileCardField :label="t('models.columnLatency')">
                    <span class="tabular-nums">{{ formatLatency(m.latency_ms) }}</span>
                  </MobileCardField>
                  <MobileCardField :label="t('models.columnThroughput')">
                    <span class="tabular-nums">{{ formatThroughputTps(m.throughput_tps) }}</span>
                  </MobileCardField>
                </div>
                <template #actions>
                  <CopyButton :text="m.name" size="icon-sm" label-key="models.copyName" :test-id="`model-copy-${m.id}`" />
                </template>
              </MobileCard>
            </MobileCardList>
          </template>
          <TableHeader>
            <TableRow>
              <!-- HOLMIUM_V1 D6(令⑥):名称/价格表头排序整链退役 —— 表头回归纯标签,
                   无 button/aria-sort/指示器;顺序 = 服务端自然序(防线 = models-no-sort.spec)。
                   UNBISEPTIUM D6(令⑥):列序 = 模型名称、计价模式、输入/M、输出/M、
                   缓存读取/M、延迟、吞吐量(Token/S)、状态;价格仅显最终价。
                   UNQUADNILIUM_V1 令⑦改判:状态指标列移至模型名称之后(第二位);
                   模型名称 sticky 固定 + 表体 wide-scroll 横滚(对标调用记录列表)。 -->
              <TableHead :class="[COL.name.cls, MODEL_STICKY_CLS]" data-col-display="identity">{{ t('models.columnId') }}</TableHead>
              <TableHead :class="COL.metric.cls" data-col-kind="state" data-col-display="multi">{{ t('models.columnStatus') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-priority="secondary">{{ t('metrics.billingMode') }}</TableHead>
              <TableHead :class="COL.num.cls">{{ t('virtualModels.columnInputPrice') }}</TableHead>
              <TableHead :class="COL.num.cls">{{ t('virtualModels.columnOutputPrice') }}</TableHead>
              <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('virtualModels.columnCachePrice') }}</TableHead>
              <TableHead :class="COL.num.cls">{{ t('models.columnLatency') }}</TableHead>
              <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('models.columnThroughput') }}</TableHead>
            </TableRow>
          </TableHeader><TableBody>
            <TableRow
              v-for="m in paged"
              :key="m.id"
              v-memo="[m]"
              data-testid="models-row"
            >
              <TableCell :class="[COL.name.cls, MODEL_STICKY_CLS]">
                <div class="flex min-w-0 flex-col gap-0.5">
                  <span class="flex items-center gap-1.5">
                    <ModelIcon
                      class="shrink-0"
                      :name="m.name"
                      :label="m.name"
                      size="size-4"
                    />
                    <TruncatedText class="min-w-0" :text="m.name" />
                    <CopyButton
                      :text="m.name"
                      size="icon-sm"
                      label-key="models.copyName"
                      :test-id="`model-copy-${m.id}`"
                    />
                  </span>
                  <span
                    v-if="m.tags?.length"
                    class="flex flex-wrap gap-1"
                  >
                    <Badge
                      v-for="tag in m.tags.slice(0, 3)"
                      :key="tag"
                      variant="secondary"
                      class="px-1.5 py-0 text-xs"
                    >
                      {{ tag }}
                    </Badge>
                    <span
                      v-if="m.tags.length > 3"
                      class="text-xs text-muted-foreground"
                    >+{{ m.tags.length - 3 }}</span>
                  </span>
                </div>
              </TableCell>
              <!-- BROMINE_V1 D4（令①）：状态器由 UptimeBars 承载（日桶四态 +
                   近窗汇总），成功率与样本降为悬停证据；判定在服务端
                   （`catalog.rs::day_status`），前端零阈值、零算术。
                   UNQUADNILIUM_V1 令⑦:状态列移至模型名称之后(第二位)。 -->
              <TableCell :class="COL.metric.cls">
                <!-- BERKELIUM D7:日桶随主数据同帧(行内 `uptime`;defer 懒挂退役)。
                     UNTRIENNIUM_V1 令⑪:状态针恒展示 24 根(slots 固定槽;缺段
                     unknown 灰针同高,>24 桶按最坏态聚合)。 -->
                <UptimeBars
                  :buckets="m.uptime?.buckets ?? []"
                  :summary="m.uptime?.summary ?? null"
                  :window-text="uptimeWindowText(m.uptime)"
                  :slots="24"
                  :window-start="m.uptime?.window_start ?? null"
                  :window-end="m.uptime?.window_end ?? null"
                  size="sm"
                />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <PricingModeBadge :mode="m.pricing_mode" />
              </TableCell>
              <!-- UNBISEPTIUM D6:三价列 = 仅最终价(原价/划线退役);per_request 行
                   按次最终价入输入列位(计价模式徽章辨义),输出/缓存列「—」 -->
              <TableCell :class="COL.num.cls">
                <span class="font-mono tabular-nums">{{ formatUsd(m.pricing_mode === 'per_request' ? (m.price_per_request ?? 0) : m.input_price) }}</span>
              </TableCell>
              <TableCell :class="COL.num.cls">
                <span class="font-mono tabular-nums">{{ m.pricing_mode === 'per_request' ? EMPTY_VALUE : formatUsd(m.output_price) }}</span>
              </TableCell>
              <TableCell :class="COL.num.cls">
                <span class="font-mono tabular-nums">{{ m.pricing_mode === 'per_request' ? EMPTY_VALUE : formatUsd(m.cache_price) }}</span>
              </TableCell>
              <!-- 延迟/吞吐 = 服务端 rollup 聚合(迁移 158;零读数 = 「—」) -->
              <TableCell :class="COL.num.cls">
                <span class="tabular-nums">{{ formatLatency(m.latency_ms) }}</span>
              </TableCell>
              <TableCell :class="COL.num.cls">
                <span class="tabular-nums">{{ formatThroughputTps(m.throughput_tps) }}</span>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        </div>
        <LoadingOverlay :active="catalogHandle.loadedOnce.value && catalogHandle.loading.value" />
      </CardContent>
    </Card>
    <!-- AMERICIUM D11(令⑩):目录分页 = 列表控件,不在卡片内;首屏图表数封顶 -->
    <PagerBar
      v-if="total > pageSize"
      :page="page"
      :page-size="pageSize"
      :total="total"
      @update:page="(p: number) => { page = p }"
      @update:page-size="(s: number) => { pageSize = s; page = 1 }"
    />
  </div>
  </AuthShell>
</template>
