<script setup lang="ts">
import { SEARCH_DEBOUNCE_MS } from '@/lib/list'
import { useTimeoutFn } from '@vueuse/core'
import { ClipboardCopy, EllipsisVertical, Network, Pencil, Plus, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { mergeToggleSnapshot, batchApi, virtualModelsApi } from '@/api'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { needsBackpage } from '@/lib/list'
import type { BatchOp, BatchResult, VirtualModelDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { t, type MessageKey } from '@/locales'
import { modelTierLabel } from '@/lib/domain/modelTier'
import { AppTooltip, LoadingOverlay } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { ModelIcon } from '@/lib/components'
import { COL } from '@/lib/columns'
import { PriceCell, PricingModeBadge } from '@/lib/components'
import { copyText } from '@/lib/copy'
import { PagerBar, FilterBar, SearchInput, TagLibraryDialog } from '@/lib/components'
import { BatchToolbar } from '@/lib/components'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
} from '@/components/ui/card'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import {
  Empty,
  EmptyContent,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Checkbox } from '@/components/ui/checkbox'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { MobileCard, MobileCardField, MobileCardList, StackTable } from '@/lib/components'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { useUiStore } from '@/stores/ui'

// AURUM_V1 D10:服务端分页(R8 名称序;页宽 clamp 1..=100)
// ORION_V1 D6:q 模糊搜索(name LIKE)服务端下推;300ms 防抖(搜索落地 →
// 重置第 1 页重拉,UsersPage/UpstreamModelsPage 范式)
const ui = useUiStore()
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const searchQuery = ref('')
const searchDebounced = ref('')
// HS-08:防抖改吃 useTimeoutFn(随作用域自动停表)。旧形态离开页面时不清计时器,
// 300ms 后照样打一次 reload = 白请求 + 向已卸载组件的 ref 写值。
const searchDebounce = useTimeoutFn(() => {
  searchDebounced.value = searchQuery.value.trim()
  page.value = 1
  reload()
}, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(searchQuery, () => searchDebounce.start())
// WO-141 令⑬:厂商筛选(服务端名称派生归因;选项 = 信封 vendors 全量,稳定自洽)
const filterVendor = ref('')
const vendors = computed(() => listHandle.data.value?.vendors ?? [])
watch(filterVendor, () => { page.value = 1; reload() })
const listHandle = useAsyncData(signal => virtualModelsApi.virtualModels(page.value, pageSize.value, searchDebounced.value === '' ? undefined : searchDebounced.value, filterVendor.value === '' ? undefined : filterVendor.value, signal), { arrayKey: 'virtual_models' })
const models = computed(() => listHandle.data.value?.virtual_models ?? [])
const total = computed(() => listHandle.data.value?.total ?? 0)

/** GERMANIUM_V1 D6(业主令③):行菜单复制模型名称(反馈单源 = copyText)。
 *  UNQUADUNIUM_V1 令②:菜单项不持复制态计时器(吐司即反馈;图标静态)。 */
async function copyName(m: { id: number, name: string }) {
  await copyText(m.name)
}

function reload() {
  void listHandle.run()
}

// UNBIOCTIUM_V1 批5 U5-1(业主令⑦):价格同步触发/管理面整体迁往系统设置页
// 「模型数据同步器」(ModelSyncCard);本页回归纯模型表格板块(令⑥同律)。

// ZENITH D2:只读加载失败 → toast(错误细节不上页面;列表呈空态卡 + 重试)
watch(listHandle.error, (e) => { if (e) notifyError(e) })

// ZENITH D1:行级移除 + 服务端分页 total 同步递减(整表重取退役后 pager 口径仍真实)
function dropRow(id: number, backpage = true) {
  listHandle.removeItem<VirtualModelDto>(item => item.id === id)
  const d = listHandle.data.value
  if (!d) return
  listHandle.data.value = { ...d, total: Math.max(0, d.total - 1) }
  if (backpage)
    maybeBackpage()
}

/** PINNACLE_V1 D5·V3:删行后当前页删空且非首页 → 回退一页(导航语义,非整表重取禁区);
 *  批量逐项删除时由循环结束后统一调用一次,避免循环中途重取错位 */
function maybeBackpage() {
  const d = listHandle.data.value
  if (d && needsBackpage(d.virtual_models.length, page.value)) {
    page.value -= 1
    reload()
  }
}

watch(pageSize, () => {
  page.value = 1
  reload()
})

// RECTIFY_V3 D4:行点击直达分流规则子页
const router = useRouter()

// ---- 批量管理(PORTAL_V2 §5.4;AURUM_V1 D10:翻页不清理跨页选择,仅批量成功后清理)----
const batch = useBatchSelection(() => models.value.map(m => m.id))
const batchBusy = ref(false)

async function runBatch(op: BatchOp) {
  const ids = [...batch.selected.value]
  if (ids.length === 0) return
  const ok = await ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r: BatchResult = await batchApi.batch('virtual-models', ids, op)
    notifyBatchResult(r)
    // ZENITH D1:批量逐项行级更新(删除移行/启停就地替换),零整表重取
    for (const item of r.results) {
      if (!item.ok) {
        notifyErrorText(batchErrorLabel(item.id, item.error))
        continue
      }
      if (op === 'delete') {
        dropRow(Number(item.id), false)
      }
      else {
        listHandle.patchItem<VirtualModelDto>(row => row.id === Number(item.id), row => ({ ...row, is_active: op === 'enable' }))
      }
    }
    batch.clear()
    if (op === 'delete')
      maybeBackpage()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

// 行内启停 busy(RECTIFY_V1 D6)
const statusBusy = ref<number | null>(null)

async function setStatus(m: VirtualModelDto, active: boolean) {
  statusBusy.value = m.id
  try {
    // NEXUS_V1 D1:Switch 字段以请求意图为准;未命中 applySnapshot 兜底 run()
    const updated = await virtualModelsApi.updateVirtualModel(m.id, { is_active: active })
    await listHandle.applySnapshot<VirtualModelDto>(
      item => item.id === m.id,
      () => mergeToggleSnapshot(updated, 'is_active', active),
    )
    notifySuccess(active ? 'status.active' : 'status.inactive')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    statusBusy.value = null
  }
}

const { ask } = useConfirm()

async function remove(m: VirtualModelDto) {
  const ok = await ask({
    title: t('virtualModels.deleteConfirmTitle', { name: m.name }),
    body: t('virtualModels.deleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await virtualModelsApi.deleteVirtualModel(m.id)
    notifySuccess('common.deleteSuccess')
    // ZENITH D1:删除 → 行级移除(零整表重取)
    dropRow(m.id)
  }
  catch (e) {
    notifyError(e)
  }
}

function strategyLabel(s: string): string {
  return t(`strategy.${s}` as MessageKey)
}

// CADMIUM_V1 R9b(AC-17 运营面):可服务腿 < 2 ⇒ 分流策略与权重是死配置
// (单候选无 failover 可言,权重无分布对象)。`routable_legs` 是列表面派生列,
// 详情/写响应不带 ⇒ undefined 时不出提示(宁可缺省,不猜 0)。
function failoverInactive(m: VirtualModelDto): boolean {
  return m.routable_legs !== undefined && m.routable_legs < 2
}

// ── 公共标签库管理(平台模型多选候选集;唯一事实源;弹层独立件) ──
const tagDialog = ref(false)
function openTags(): void {
  tagDialog.value = true
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- UNHEXBIUM W1(令①):筛选行唯一容器 = FilterBar(卡级置于 CardContent 首行;
         旧形态 CardHeader 三子项被 grid 挤行 ⇒ 搜索框掉第二行)。 -->
    <Card>
      <CardContent class="flex flex-col gap-4 pt-6">
        <FilterBar>
          <Select
            :model-value="filterVendor === '' ? 'all' : filterVendor"
            @update:model-value="(v: unknown) => { filterVendor = v === 'all' ? '' : String(v ?? '') }"
          >
            <SelectTrigger
              class="w-full sm:w-40"
              data-testid="platform-models-vendor-filter"
              :aria-label="t('models.filterAllVendors')"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{{ t('models.filterAllVendors') }}</SelectItem>
              <SelectItem
                v-for="v in vendors"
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
          <SearchInput
            v-model="searchQuery"
            :placeholder="t('virtualModels.searchPlaceholder')"
            testid="platform-models-search"
          />
          <template #actions>
            <Button variant="outline" @click="openTags">
              {{ t('virtualModels.manageTags') }}
            </Button>
            <Button @click="router.push('/console/models/platform/new')">
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('common.create') }}
            </Button>
          </template>
        </FilterBar>
        <!-- CRAFT_V1 D10: 常驻渲染 + 刷新 overlay;骨架仅首载 -->
        <div class="relative">
        <BatchToolbar
          v-if="listHandle.phase.value === 'ready'"
          :count="batch.count.value"
          :busy="batchBusy"
          @action="runBatch"
          @clear="batch.clear()"
        />
        <!-- VANADIUM_V1 D3(第二十一次后令②,V113):四态吃门面单源 `phase` —— 旧形态骨架与
           空态并列 v-if ⇒ 首帧「还没有平台模型」与骨架同屏;错误/空自此双分。 -->
        <div
          v-if="listHandle.phase.value === 'loading'"
          class="flex flex-col gap-2"
        >
          <Skeleton
            v-for="i in 4"
            :key="i"
            class="h-10"
          />
        </div>
        <Empty
          v-if="listHandle.phase.value === 'error'"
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
          v-if="listHandle.phase.value === 'empty'"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Network" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('virtualModels.empty') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button
              variant="outline"
              size="sm"
              @click="router.push('/console/models/platform/new')"
            >
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('virtualModels.createTitle') }}
            </Button>
          </EmptyContent>
        </Empty>
        <!-- V175(SELENIUM_V1 R5):口径说明落表级说明行,表头单行律 -->
        <p
          v-if="listHandle.phase.value === 'ready'"
          class="mb-2 text-xs text-muted-foreground"
        >
          {{ t('models.availabilityLegs') }}
        </p>
        <StackTable
          v-if="listHandle.phase.value === 'ready'"
        >
          <template #mobile>
            <MobileCardList :rows="models">
              <MobileCard
                v-for="m in models"
                :key="m.id"
                :title="m.name"
                :testid="`platform-model-mobile-${m.id}`"
                :selected="batch.selected.value.has(m.id)"
                @click="router.push(`/console/models/platform/${m.id}`)"
              >
                <template #leading>
                  <span @click.stop>
                    <Checkbox
                      :model-value="batch.selected.value.has(m.id)"
                      :aria-label="m.name"
                      class="mt-0.5"
                      @update:model-value="() => batch.toggle(m.id)"
                    />
                  </span>
                  <ModelIcon class="mt-0.5 shrink-0" :name="m.name" :model-vendor-key="m.vendor_key" :label="m.name" size="size-4" />
                </template>
                <template #badge>
                  <Badge v-if="failoverInactive(m)" variant="outline" class="text-muted-foreground">{{ t('virtualModels.failoverInactive') }}</Badge>
                </template>
                <div v-if="m.description" class="mb-2 text-xs text-muted-foreground">{{ m.description }}</div>
                <div v-if="m.tags?.length" class="mb-2 flex flex-wrap gap-1">
                  <Badge v-for="tag in m.tags.slice(0, 6)" :key="tag" variant="secondary" class="px-1.5 py-0 text-xs">{{ tag }}</Badge>
                  <span v-if="m.tags.length > 6" class="text-xs text-muted-foreground">+{{ m.tags.length - 6 }}</span>
                </div>
                <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                  <MobileCardField :label="t('models.columnPrice')">
                    <PriceCell
                      :input="m.sale_input_price ?? m.input_price"
                      :output="m.sale_output_price ?? m.output_price"
                      :cache="m.sale_cache_price ?? m.cache_price"
                      :cache-write="m.sale_cache_write_price ?? m.cache_write_price"
                      :base-input="m.input_price"
                      :base-output="m.output_price"
                      :base-cache="m.cache_price"
                      :base-cache-write="m.cache_write_price"
                      :base-per-request="m.price_per_request"
                      :mode="m.pricing_mode"
                      :per-request="m.sale_price_per_request ?? m.price_per_request"
                    />
                  </MobileCardField>
                  <MobileCardField :label="t('models.columnAvailability')">
                    <span class="tabular-nums">{{ m.routable_legs ?? 0 }}/{{ m.registered_legs ?? 0 }}</span>
                  </MobileCardField>
                  <MobileCardField :label="t('virtualModels.columnStrategy')">
                    {{ strategyLabel(m.routing_policy_kind ?? 'priority_weight') }}
                  </MobileCardField>
                  <MobileCardField :label="t('metrics.billingMode')">
                    <PricingModeBadge :mode="m.pricing_mode" />
                  </MobileCardField>
                  <MobileCardField :label="t('virtualModels.columnTier')">
                    <Badge :variant="m.model_tier === 'normal' ? 'outline' : 'secondary'" class="tabular-nums">{{ modelTierLabel(m.model_tier) }}</Badge>
                  </MobileCardField>
                </div>
                <template #actions>
                  <span @click.stop>
                    <Switch
                      :model-value="m.is_active"
                      :disabled="statusBusy === m.id"
                      :aria-label="m.name"
                      @update:model-value="(v: boolean) => setStatus(m, v)"
                    />
                  </span>
                  <Button variant="outline" size="sm" data-testid="platform-models-copy-name" @click.stop="copyName(m)">{{ t('models.copyName') }}</Button>
                  <Button variant="outline" size="sm" @click.stop="router.push(`/console/models/platform/${m.id}/edit`)">{{ t('common.edit') }}</Button>
                  <Button variant="destructive" size="sm" @click.stop="remove(m)">{{ t('common.delete') }}</Button>
                </template>
              </MobileCard>
            </MobileCardList>
          </template>
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.check.cls">
                <Checkbox
                  :model-value="batch.allSelected.value"
                    :indeterminate="batch.someSelected.value"
                  :aria-label="t('batch.selectAll')"
                  @update:model-value="() => batch.toggleAll()"
                />
              </TableHead>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('virtualModels.columnName') }}</TableHead>
              <TableHead :class="COL.badge.cls">{{ t('virtualModels.columnStrategy') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-priority="secondary">{{ t('metrics.billingMode') }}</TableHead>
              <!-- COBALT_V1 D12(V352):计价单轨 —— 三价合一格 + 档位徽标 + 可用率
                   (旧「原价」列与「倍率」列随第二价格轨退役) -->
              <!-- EINSTEINIUM_V1 D3:价格 = 双行度量(输入+输出/缓存),吃 metric 档
                   (num 档 104px 装不下;m01 [iii]/[iv] 1024 实测 +26px 溢出)。 -->
              <TableHead :class="COL.metric.cls" data-col-display="metric">{{ t('models.columnPrice') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-priority="secondary">{{ t('virtualModels.columnTier') }}</TableHead>
              <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('models.columnAvailability') }}</TableHead>
              <TableHead :class="COL.state.cls" data-col-kind="state">{{ t('virtualModels.columnActive') }}</TableHead>
              <TableHead :class="COL.action.cls" />
            </TableRow>
          </TableHeader><TableBody>
            <!-- NEXUS_V2 D7:行级 v-memo,勾选切换只重渲染受影响行(性能契约) -->
            <TableRow
              v-for="m in models"
              :key="m.id"
              v-memo="[m, batch.selected.value.has(m.id), statusBusy === m.id]"
              class="cursor-pointer"
              :aria-label="m.name"
              tabindex="0"
              @click="router.push(`/console/models/platform/${m.id}`)"
              @keydown.enter="router.push(`/console/models/platform/${m.id}`)"
            >
              <TableCell :class="COL.check.cls" @click.stop>
                <Checkbox
                  :model-value="batch.selected.value.has(m.id)"
                  :aria-label="m.name"
                  @update:model-value="() => batch.toggle(m.id)"
                />
              </TableCell>
              <TableCell :class="COL.name.cls">
                <!-- GERMANIUM_V1 D11(业主令⑤):家族图标由模型名首 token 派生;
                     未命中落中性兜底,禁首字母方块伪装品牌图标(`ModelIcon` 单点)。 -->
                <div class="flex items-center gap-1.5 font-mono text-md font-medium">
                  <ModelIcon
                    class="shrink-0"
                    :name="m.name"
                    :model-vendor-key="m.vendor_key"
                    :label="m.name"
                    size="size-4"
                  />
                  <TruncatedText class="min-w-0" :text="m.name" />
                </div>
                <div
                  v-if="m.description"
                  class="text-muted-foreground text-xs"
                >
                  <TruncatedText :text="m.description" />
                </div>
                <div
                  v-if="m.tags?.length"
                  class="flex flex-wrap gap-1"
                >
                  <Badge
                    v-for="tag in m.tags.slice(0, 4)"
                    :key="tag"
                    variant="secondary"
                    class="px-1.5 py-0 text-xs"
                  >
                    {{ tag }}
                  </Badge>
                  <span
                    v-if="m.tags.length > 4"
                    class="text-xs text-muted-foreground"
                  >+{{ m.tags.length - 4 }}</span>
                </div>
                <!-- CADMIUM_V1 R9b:可服务腿 < 2 ⇒ 分流策略与权重是死配置,让死配置可见。
                     徽标住名称格(UsersPage 身份列合流同一先例):策略格是 badge 窄档,
                     双徽标曾实测墨迹 +21px 越内容盒(m01 @1024 机检),本格 160px 档有余量 -->
                <Badge
                  v-if="failoverInactive(m)"
                  variant="outline"
                  class="text-muted-foreground"
                >{{ t('virtualModels.failoverInactive') }}</Badge>
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <!-- **ZINC_V1 D1(v3.1)连带**：徽标档的声明宽是**截断上界**（`fit:'flex'`
                     的档契约 = 可截断 + 看全值），v3 的 δ 均摊曾把长值「喂宽」掩盖了
                     本格缺截断载体的事实；v3.1 无 δ 兜底 ⇒ 长值直接越出格内容盒
                     （e2e `m01 [iii]/[iv]`：`Weighted Round Robin` 126.1px、
                     `rejected_signature` 类机器码同族）。载体 = `max-w-full` +
                     内层 `truncate`（盒恒 ≤ 内容盒）+ `AppTooltip` 看全值。 -->
                <AppTooltip :label="strategyLabel(m.routing_policy_kind ?? 'priority_weight')">
                  <Badge variant="outline" class="max-w-full">
                    <span class="min-w-0 truncate">{{ strategyLabel(m.routing_policy_kind ?? 'priority_weight') }}</span>
                  </Badge>
                </AppTooltip>
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <PricingModeBadge :mode="m.pricing_mode" />
              </TableCell>
              <TableCell :class="COL.metric.cls" data-col-display="metric">
                <PriceCell
                  :input="m.sale_input_price ?? m.input_price"
                  :output="m.sale_output_price ?? m.output_price"
                  :cache="m.sale_cache_price ?? m.cache_price"
                  :cache-write="m.sale_cache_write_price ?? m.cache_write_price"
                  :base-input="m.input_price"
                  :base-output="m.output_price"
                  :base-cache="m.cache_price"
                  :base-cache-write="m.cache_write_price"
                  :base-per-request="m.price_per_request"
                  :mode="m.pricing_mode"
                  :per-request="m.sale_price_per_request ?? m.price_per_request"
                />
              </TableCell>
              <!-- COBALT_V1 D14(V355):档位徽标(普通/测试/免费);ROENTGENIUM TG07:
                   价格列已按有效售价(基准 × 倍率)投影,free 档倍率 0 ⇒ 自然显示 $0.00 -->
              <TableCell :class="COL.badge.cls">
                <Badge
                  :variant="m.model_tier === 'normal' ? 'outline' : 'secondary'"
                  class="tabular-nums"
                >
                  {{ modelTierLabel(m.model_tier) }}
                </Badge>
              </TableCell>
              <TableCell :class="COL.num.cls">
                <span class="tabular-nums">{{ m.routable_legs ?? 0 }}/{{ m.registered_legs ?? 0 }}</span>
              </TableCell>
              <TableCell
                :class="COL.state.cls"
                @click.stop
              >
                <!-- 行内开关(RECTIFY_V1 D6);RECTIFY_V3 D4:行点击直达,交互格 stopPropagation -->
                <Switch
                  :model-value="m.is_active"
                  :disabled="statusBusy === m.id"
                  :aria-label="m.name"
                  @update:model-value="(v: boolean) => setStatus(m, v)"
                />
              </TableCell>
              <TableCell
                :class="COL.action.cls"
              >
                <DropdownMenu>
                  <DropdownMenuTrigger as-child>
                    <Button
                      data-testid="row-more"
                      variant="ghost"
                      size="icon-sm"
                      :aria-label="t('common.moreActions')"
                      @click.stop
                    >
                      <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    <DropdownMenuItem as-child>
                      <RouterLink :to="`/console/models/platform/${m.id}`">
                        <MorphIcon :icon="Network" reducedMotion="user" />
                        {{ t('virtualModels.routesAction') }}
                      </RouterLink>
                    </DropdownMenuItem>
                    <!-- GERMANIUM_V1 D6(业主令③):行菜单复制模型名称(此前全仓
                         行菜单内零复制先例 ⇒ 复制必经弹层或手选;单源 copyText)。 -->
                    <DropdownMenuItem
                      data-testid="platform-models-copy-name"
                      @click="copyName(m)"
                    >
                      <MorphIcon :icon="ClipboardCopy" reducedMotion="user" />
                      {{ t('models.copyName') }}
                    </DropdownMenuItem>
                    <DropdownMenuItem @click="router.push(`/console/models/platform/${m.id}/edit`)">
                      <MorphIcon :icon="Pencil" reducedMotion="user" />
                      {{ t('common.edit') }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      variant="destructive"
                      @click="remove(m)"
                    >
                      <MorphIcon :icon="Trash2" reducedMotion="user" />
                      {{ t('common.delete') }}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <!-- AURUM_V1 D10:服务端分页(与 UsersPage PagerBar 同式) -->
        <div
          v-if="models.length > 0"
          class="mt-4"
        >
          <PagerBar
            v-model:page="page"
            v-model:page-size="pageSize"
            :total="total"
            @update:page="reload"
            
          />
        </div>
        <LoadingOverlay :active="listHandle.loadedOnce.value && listHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <TagLibraryDialog v-model:open="tagDialog" />
  </div>
</template>
