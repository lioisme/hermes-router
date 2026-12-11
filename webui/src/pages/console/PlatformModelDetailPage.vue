<script setup lang="ts">
/**
 * 平台模型详情 —— 上游（分流规则）**只读审裁**视图（FERRUM_V1 D4；令⑦ / ADR-FR-04）。
 *
 * RADON_V1 D6/D9:映射唯一写权回到管理端 —— 本页提供「实例模型 → 平台模型」
 * 的添加/编辑(权重/优先级)与删除;实例模型身份只能来自平台实例目录,
 * 页面不再有自由 Base URL/Key 输入(旧 `producer` 绑定通路已物理退役)。
 */
import { computed, ref, watch } from 'vue'
import { useTimeoutFn } from '@vueuse/core'
import { useRoute } from 'vue-router'
import { Inbox, Pencil, RotateCcw, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { mergeToggleSnapshot, providerInstancesApi, virtualModelsApi } from '@/api'
import type { EntityHealthDto, ProviderInstanceModel, RouteDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useConfirm } from '@/composables/useConfirm'
import { t } from '@/locales'
import { modelTierLabel } from '@/lib/domain/modelTier'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { EMPTY_VALUE, formatEpochSeconds } from '@/lib/format'
import { formatNumber } from '@/lib/money'
import { qualifiedName } from '@/lib/domain/qualifiedName'
import { inactiveBadge } from '@/lib/status'
import { cn } from '@/lib/utils'
import { Badge } from '@/components/ui/badge'
import { PageHeader } from '@/lib/components'
import { DriverIcon } from '@/lib/components'
import { KvRow } from '@/lib/components'
import { PriceCell } from '@/lib/components'
import { HealthBadge, ModelIcon } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Checkbox } from '@/components/ui/checkbox'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { BatchToolbar, NumberInput, PagerBar, RowActions, StackTable } from '@/lib/components'
import { useClientPager } from '@/composables/useClientPager'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { useBatchSelection } from '@/composables/useBatchSelection'

const route = useRoute()
const vmId = computed(() => Number(route.params.id))

const routesHandle = useAsyncData(signal => virtualModelsApi.routes(vmId.value, signal))
// URANIUM D5(业主第九十一次令⑥):模型行拉取 —— 详情页定价区数据源
// (此前详情页零价格呈现,与列表/编辑面不一致)
const modelHandle = useAsyncData(signal => virtualModelsApi.virtualModel(vmId.value, signal))
const model = computed(() => modelHandle.data.value)
// 模型名(标题展示;PORTAL_V2 B6:不再显示 #id)
// URANIUM D5:vmName 改由模型行派生(单一拉取,原 void 拉取退役)——
// 失败经 modelHandle.error 呈现,标题回落 #id,错误细节不上页面
const vmName = computed(() => modelHandle.data.value?.name ?? null)

const routes = computed(() => routesHandle.data.value ?? [])

// WO-123 令⑨:分流规则表客户端分页(单模型路由行数有限)
const { page: routePage, pageSize: routePageSize, paged: routesPaged, total: routesTotal } = useClientPager(() => routes.value)

/** CAESIUM_V1 D9(业主要求⑨):这条腿为何不会被调用(取调用期筛除序)。
 *  `undefined` = 旗标缺省(旧快照/写响应未带)⇒ 不判,零假阳性。 */
function unroutable(r: RouteDto): string | null {
  if (r.channel_is_active === false) return t('virtualModels.routeChannelInactive')
  if (r.physical_model_is_active === false) return t('virtualModels.routePhysicalInactive')
  return null
}

// ZENITH D2:只读加载失败 → toast(错误细节不上页面;路由列表呈空态卡 + 重试)
watch(routesHandle.error, (e) => { if (e) notifyError(e) })

const { ask } = useConfirm()

// CRAFT_V1 D9: 分流规则行内启停(受控范式:快照原位替换,禁乐观更新)
// NEXUS_V1 D1:updateRoute 经 信封键由类型钉死(TY-03);Switch 字段以请求意图为准
const routeRowBusy = ref<number | null>(null)
const instancesHandle = useAsyncData(() => providerInstancesApi.list(1, 200), {
  queryKey: ['radon-route-instances'],
  arrayKey: 'provider_instances',
})
const instances = computed(() => instancesHandle.data.value?.provider_instances ?? [])
// LAWRENCIUM_V1 D3(令④):两级映射 —— 先实例,再该实例内模型(带搜索)
// DUBNIUM_V1 D4:实例/上游模型 id = 专业 ID(`pi_*`/`mdl_*`),'' = 未选
const mappingInstanceId = ref('')
const modelQuery = ref('')
// ST-05:读态归 useAsyncData(禁页内手搓 loading ref);`immediate:false` = 弹层按需取
const instanceModelsHandle = useAsyncData(
  () => providerInstancesApi.instanceModels(mappingInstanceId.value, {
    page: 1,
    page_size: 100,
    q: modelQuery.value.trim() || undefined,
  }),
  {
    queryKey: ['radon-route-instance-models'],
    arrayKey: 'instance_models',
    immediate: false,
  },
)
const instanceModels = computed<ProviderInstanceModel[]>(
  () => instanceModelsHandle.data.value?.instance_models ?? [],
)
const modelsLoading = instanceModelsHandle.loading

async function loadInstanceModels() {
  if (!mappingInstanceId.value) {
    instanceModelsHandle.data.value = null
    return
  }
  await instanceModelsHandle.run()
}
// UNTRIHEXIUM_V1 令③(2026-11-19):映射编辑免重选 —— 编辑态打开时该 watcher
// 晚于 editMapping 的表单回填执行(pre-flush),无条件清空曾把已选上游模型抹掉
// ⇒ 选择器恒空、必须手动重选。编辑态(mappingEditing 非空)不清空;创建态维持
// 「换实例 ⇒ 清上游模型重选」的既有 UX。
watch(mappingInstanceId, () => {
  if (!mappingEditing.value) mappingForm.value.physical_model_id = ''
  void loadInstanceModels()
})
// HS-08 契约②:计时器走 useTimeoutFn(随作用域停表,禁手搓 setTimeout)
const { start: armModelSearch, stop: stopModelSearch } = useTimeoutFn(
  () => { void loadInstanceModels() },
  300,
  { immediate: false },
)
watch(modelQuery, () => {
  stopModelSearch()
  armModelSearch()
})
const mappingOpen = ref(false)
const mappingSubmitting = ref(false)
const mappingEditing = ref<RouteDto | null>(null)
const mappingForm = ref({ physical_model_id: '', weight: 1, priority: 0 })

async function openMapping() {
  mappingEditing.value = null
  mappingInstanceId.value = instances.value[0]?.id ?? ''
  modelQuery.value = ''
  mappingForm.value = { physical_model_id: '', weight: 1, priority: 0 }
  await loadInstanceModels()
  mappingForm.value.physical_model_id = instanceModels.value[0]?.id ?? ''
  mappingOpen.value = true
}

async function editMapping(r: RouteDto) {
  mappingEditing.value = r
  const inst = instances.value.find(i => i.slug === r.channel_slug)
  mappingInstanceId.value = inst?.id ?? ''
  modelQuery.value = r.vendor_model_id
  mappingForm.value = {
    physical_model_id: r.physical_model_id,
    weight: r.weight,
    priority: r.priority,
  }
  await loadInstanceModels()
  if (!instanceModels.value.some(m => m.id === r.physical_model_id)) {
    modelQuery.value = ''
    await loadInstanceModels()
  }
  mappingOpen.value = true
}

async function submitMapping() {
  // DUBNIUM_V1 D4:路由写面收上游模型专业 ID(physical_model_uid)。
  if (!mappingForm.value.physical_model_id) return
  mappingSubmitting.value = true
  try {
    if (mappingEditing.value) {
      const updated = await virtualModelsApi.updateRoute(vmId.value, mappingEditing.value.id, {
        physical_model_uid: mappingForm.value.physical_model_id,
        weight: mappingForm.value.weight,
        priority: mappingForm.value.priority,
      })
      await routesHandle.applySnapshot<RouteDto>(row => row.id === updated.id, () => updated)
    }
    else {
      // UNTRIHEXIUM_V1 令⑧(2026-11-19):创建回传单行快照 ⇒ 行级头插
      // (零整列表重取);modelHandle(KPI/可用率面)仍随写后一致刷新
      const created = await virtualModelsApi.createRoute(vmId.value, {
        physical_model_uid: mappingForm.value.physical_model_id,
        weight: mappingForm.value.weight,
        priority: mappingForm.value.priority,
      })
      routesHandle.data.value = [created, ...(routesHandle.data.value ?? [])]
    }
    await modelHandle.run()
    mappingOpen.value = false
    notifySuccess(mappingEditing.value ? 'common.updateSuccess' : 'common.createSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    mappingSubmitting.value = false
  }
}
// 历史任务书 D3（CADMIUM R9）的 last_routable_leg 放行通路已随业主
// 2026-12-11 第二批令退役：停用/删除最后一条腿不再 409。
async function toggleRoute(r: RouteDto, is_active: boolean) {
  routeRowBusy.value = r.id
  try {
    const updated = await virtualModelsApi.updateRoute(vmId.value, r.id, { is_active })
    await routesHandle.applySnapshot<RouteDto>(
      row => row.id === r.id,
      () => mergeToggleSnapshot(updated, 'is_active', is_active),
    )
    await modelHandle.run()
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    routeRowBusy.value = null
  }
}

const routeHealthBusy = ref<number | null>(null)

function healthLabel(h?: EntityHealthDto): string {
  switch (h?.state) {
    case 'cooling':
      return t('health.cooling')
    case 'open':
      return t('health.open')
    case 'retired':
      return t('health.retired')
    default:
      return t('health.active')
  }
}

function routeCapacityLabel(r: RouteDto): string {
  const c = r.capacity
  if (!c) return t('provider.capacityUnavailable')
  if (c.busy) return t('provider.routeCapacityBusy')
  if (!c.instance_free) return t('provider.routeCapacityFull')
  return t('provider.routeCapacityIdle')
}

function healthDetail(h?: EntityHealthDto): string {
  if (!h) return ''
  const reason = h.reason ? ` · ${h.reason}` : ''
  if (h.state === 'cooling' || h.state === 'open') {
    const until = h.cooldown_until ? formatEpochSeconds(h.cooldown_until) : ''
    return `${t('health.until', { time: until })}${reason}`
  }
  return h.state === 'retired' ? `${t('health.retired')}${reason}` : ''
}

async function resetRouteHealth(r: RouteDto) {
  const ok = await ask({
    title: t('health.reset'),
    body: r.vendor_model_id,
    confirmText: t('health.reset'),
  })
  if (!ok) return
  routeHealthBusy.value = r.id
  try {
    await virtualModelsApi.resetRouteHealth(vmId.value, r.id)
    notifySuccess('health.resetDone')
    await routesHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    routeHealthBusy.value = null
  }
}

async function remove(r: RouteDto) {
  const ok = await ask({
    title: t('virtualModels.routeDeleteConfirmTitle'),
    body: t('virtualModels.routeDeleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await virtualModelsApi.deleteRoute(vmId.value, r.id)
    notifySuccess('common.deleteSuccess')
    // ZENITH D1:删除 → 行级移除(零整表重取)
    routesHandle.removeItem<RouteDto>(row => row.id === r.id)
    await modelHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
}

// ── WO-120 令④⑤:分流规则表多选 + 批量启停/删除(行内动作改图标菜单)──
const batch = useBatchSelection(() => routes.value.map(r => r.id))
const batchBusy = ref(false)

async function runRouteBatch(kind: 'enable' | 'disable' | 'delete'): Promise<void> {
  const ids = [...batch.selected.value as Set<number>]
  if (ids.length === 0) return
  const ok = await ask({
    title: kind === 'delete'
      ? t('virtualModels.routeDeleteConfirmTitle')
      : t(`batch.${kind}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: kind === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const result = await virtualModelsApi.batchRoutes(vmId.value, ids, kind)
    notifyBatchResult(result)
    for (const item of result.results.filter(x => !x.ok)) {
      notifyErrorText(batchErrorLabel(item.id, item.error))
    }
    for (const item of result.results.filter(x => x.ok)) {
      const routeId = Number(item.id)
      if (kind === 'delete') {
        routesHandle.removeItem<RouteDto>(r => r.id === routeId)
      }
      else {
        routesHandle.patchItem<RouteDto>(
          r => r.id === routeId,
          r => ({ ...r, is_active: kind === 'enable' }),
        )
      }
    }
    await modelHandle.run()
    batch.clear()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('virtualModels.detailTitle', { name: vmName ?? EMPTY_VALUE })"
      :loading="routesHandle.loading.value"
      back-to="/console/models/platform"
    >
      <!-- XENON_V1 D12/V260:页题 = 模型身份 ⇒ 必挂 ModelIcon -->
      <template #icon>
        <ModelIcon
          :name="vmName"
          :label="vmName ?? undefined"
          size="size-6"
        />
      </template>
    </PageHeader>

    <!-- URANIUM D5(业主第九十一次令⑥):定价区 —— 模式/三价/按次价/档位常显 -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('virtualModels.sectionPricing') }}</CardTitle>
      </CardHeader>
      <CardContent class="flex flex-col gap-1">
        <template v-if="model">
          <KvRow :label="t('virtualModels.pricingMode_per_token')">
            <span class="font-mono tabular-nums">{{ model.pricing_mode === 'per_request' ? t('virtualModels.pricingMode_per_request') : t('virtualModels.pricingMode_per_token') }}</span>
          </KvRow>
          <!-- LAWRENCIUM_V1 D5(令⑧):价格 = 有效售价(基准 × 出售倍率);
               D6(令⑩):free/test 类型不改价格,只改 payer(平台代付) -->
          <PriceCell
            :input="model.sale_input_price ?? model.input_price"
            :output="model.sale_output_price ?? model.output_price"
            :cache="model.sale_cache_price ?? model.cache_price"
            :cache-write="model.sale_cache_write_price ?? model.cache_write_price"
            :base-input="model.input_price"
            :base-output="model.output_price"
            :base-cache="model.cache_price"
            :base-cache-write="model.cache_write_price"
            :base-per-request="model.price_per_request"
            :mode="model.pricing_mode"
            :per-request="model.sale_price_per_request ?? model.price_per_request"
          />
          <KvRow v-if="model.model_tier !== 'normal'" :label="t('virtualModels.fieldTier')">
            <span class="text-xs">{{ modelTierLabel(model.model_tier) }}</span>
          </KvRow>
        </template>
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle>{{ t('virtualModels.sectionBasic') }}</CardTitle>
      </CardHeader>
      <CardContent v-if="model" class="flex flex-col gap-1">
        <KvRow :label="t('virtualModels.fieldVendor')">
          <span>{{ model.vendor_display_name || model.vendor_key || EMPTY_VALUE }}</span>
        </KvRow>
        <KvRow :label="t('virtualModels.fieldContextWindow')">
          <span class="font-mono tabular-nums">{{ model.context_window ?? EMPTY_VALUE }}</span>
        </KvRow>
        <KvRow :label="t('virtualModels.fieldMaxOutputTokens')">
          <span class="font-mono tabular-nums">{{ model.max_output_tokens ?? EMPTY_VALUE }}</span>
        </KvRow>
        <KvRow :label="t('virtualModels.fieldInputModalities')">
          <span class="font-mono">{{ (model.input_modalities ?? []).join(', ') || EMPTY_VALUE }}</span>
        </KvRow>
        <KvRow :label="t('virtualModels.fieldOutputModalities')">
          <span class="font-mono">{{ (model.output_modalities ?? []).join(', ') || EMPTY_VALUE }}</span>
        </KvRow>
        <KvRow :label="t('virtualModels.fieldTags')">
          <span class="flex flex-wrap gap-1">
            <Badge v-for="tag in model.tags ?? []" :key="tag" variant="secondary">{{ tag }}</Badge>
            <span v-if="!(model.tags ?? []).length">{{ EMPTY_VALUE }}</span>
          </span>
        </KvRow>
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle>{{ t('virtualModels.routesAction') }}</CardTitle>
        <CardAction>
          <Button size="sm" @click="openMapping">{{ t('provider.addMapping') }}</Button>
        </CardAction>
      </CardHeader>
      <CardContent>
        <template v-if="model?.capacity_limit !== undefined">
          <KvRow :label="t('virtualModels.capacityLimit')">
            <span class="font-mono tabular-nums" data-testid="model-capacity-limit">{{ model.capacity_limit === 0 ? t('virtualModels.capacityUnlimited') : formatNumber(model.capacity_limit) }}</span>
          </KvRow>
        </template>
        <div
          v-if="routesHandle.phase.value === 'loading'"
          class="flex flex-col gap-2"
        >
          <Skeleton
            v-for="i in 3"
            :key="i"
            class="h-10"
          />
        </div>
        <Empty
          v-else-if="routes.length === 0"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('virtualModels.routeEmpty') }}</EmptyTitle>
          </EmptyHeader>
          <!-- UNTRITRIUM 批2(令⑦):禁重试钮 —— 错误态由 routesHandle 错误文案诚实呈现,恢复=重进页面 -->
        </Empty>
        <!-- WO-120 令④:分流规则批量工具条(多选管理;文本风) -->
        <!-- UNBIQUADIUM D1(WO-122 令⑤,账 §2 O-84 第4例根修):工具条禁携 v-if 插入
             loading/Empty/else 条件链中间 —— v-else 被夺配到工具条 ⇒ 有数据时表格
             永不渲染;同族三例(MailSendersCard 等)已修,本页同款 template v-else 包裹。 -->
        <template v-else>
        <BatchToolbar
          :count="batch.count.value"
          :busy="batchBusy"
          @action="(kind) => { void runRouteBatch(kind) }"
          @clear="batch.clear()"
        />
        <StackTable>
          <TableHeader>
            <TableRow>
              <!-- WO-120 令④:分流规则 = 可管理表 ⇒ 多选 -->
              <TableHead :class="COL.check.cls" data-col-display="control">
                <Checkbox
                  :model-value="batch.allSelected.value"
                  :indeterminate="batch.someSelected.value"
                  :aria-label="t('batch.selectAll')"
                  @update:model-value="() => batch.toggleAll()"
                />
              </TableHead>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('virtualModels.routeColumnPhysical') }}</TableHead>
              <TableHead :class="COL.num.cls" data-col-priority="secondary">
                {{ t('virtualModels.routeColumnWeight') }}
              </TableHead>
              <TableHead :class="COL.num.cls" data-col-priority="secondary">
                {{ t('virtualModels.routeColumnPriority') }}
              </TableHead>
              <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('virtualModels.routeColumnActive') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('health.title') }}</TableHead>
              <TableHead :class="COL.action.cls" />
            </TableRow>
          </TableHeader><TableBody>
            <TableRow
              v-for="r in routesPaged"
              :key="r.id"
              v-memo="[r, batch.selected.value.has(r.id), routeRowBusy === r.id]"
            >
              <TableCell :class="COL.check.cls">
                <Checkbox
                  :model-value="batch.isSelected(r.id)"
                  :aria-label="String(r.id)"
                  @update:model-value="() => batch.toggle(r.id)"
                />
              </TableCell>
              <TableCell :class="COL.name.cls + ' font-mono text-md font-medium'">
                <!-- CAESIUM_V1 D9(业主要求⑨ · 不变量 V52):行名一律取**本行自带列**。
                     旧形态经「首 100 条候选页」反查物理模型再解析 slug(两张截断表),
                     未命中即回落 `#${physical_model_id}` ⇒ 上游模型 >100 的部署上
                     「有时显示编号」的业主所见。行 VO 一直携带 `channel_slug/vendor_model_id`
                     (INNER JOIN 非空),身份自此不依赖候选页,也不依赖渠道页。 -->
                <!-- XENON_V1 D12/V260:本格的主身份 = **上游模型** ⇒ ModelIcon 随行;
                     厂商身份(左上 slug)的图标富化列未随行(在册缺口:RouteDto 无
                     `channel_vendor_icon`),按 CAESIUM D9/V52「行数据自证」纪律
                     **禁**前端反查渠道字典补位 —— 该格的厂商身份以 slug 文本承担。 -->
                <span class="flex items-center gap-1.5">
                  <ModelIcon
                    class="shrink-0"
                    :name="r.vendor_model_id"
                    :label="r.vendor_model_id"
                    size="size-4"
                  />
                  <TruncatedText :text="qualifiedName({ vendor_model_id: r.vendor_model_id, channel_slug: r.channel_slug })" />
                </span>
                <!-- 调用期候选筛除的依据随行呈现(否则「开着却永不被调用」不可诊断) -->
                <Badge
                  v-if="unroutable(r)"
                  :variant="inactiveBadge(unroutable(r)!).variant"
                  :class="cn('mt-0.5 w-fit font-sans text-2xs', inactiveBadge(unroutable(r)!).class)"
                  data-testid="route-target-unroutable"
                >{{ unroutable(r) }}</Badge>
              </TableCell>
              <TableCell :class="COL.num.cls">{{ formatNumber(r.weight) }}</TableCell>
              <TableCell :class="COL.num.cls">{{ formatNumber(r.priority) }}</TableCell>
              <TableCell :class="COL.state.cls">
                <!-- CRAFT_V1 D9: 行内 Switch 替代文本 Badge(审裁动作:停用违规腿) -->
                <Switch
                  :model-value="r.is_active"
                  :disabled="routeRowBusy === r.id"
                  :aria-label="String(r.id)"
                  @update:model-value="(v: boolean) => toggleRoute(r, v)"
                />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <HealthBadge
                  :state="(r.health?.state ?? 'active') as 'active' | 'cooling' | 'open' | 'retired'"
                  :label="healthLabel(r.health)"
                  :detail="healthDetail(r.health)"
                />
                <Badge
                  v-if="r.capacity"
                  variant="outline"
                  class="mt-1 w-fit tabular-nums"
                  data-testid="route-capacity"
                  :data-capacity-state="r.capacity.busy ? 'busy' : r.capacity.instance_free ? 'idle' : 'full'"
                >
                  {{ routeCapacityLabel(r) }} {{ formatNumber(r.capacity.inflight) }}/{{ r.capacity.limit === 0 ? t('provider.capacityUnlimited') : formatNumber(r.capacity.limit) }}
                </Badge>
              </TableCell>
              <TableCell :class="COL.action.cls">
                <!-- WO-120 令⑤:行内动作 = 图标菜单(RowActions),覆盖 WO-118 令② 文本风。
                     审裁动作 = 编辑映射 / 移除违规腿(FERRUM_V1 D4「留只读审裁」)。 -->
                <RowActions :items="[
                  { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => editMapping(r) },
                  ...(r.health && r.health.state !== 'active'
                    ? [{ key: 'reset-health', label: t('health.reset'), icon: RotateCcw, onSelect: () => { void resetRouteHealth(r) } }]
                    : []),
                  { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => { void remove(r) } },
                ]"
/>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar class="mt-4" :page="routePage" :page-size="routePageSize" :total="routesTotal" @update:page="(p: number) => (routePage = p)"  @update:page-size="(s: number) => (routePageSize = s)"/>
        </template>
      </CardContent>
    </Card>
    <Dialog :open="mappingOpen" @update:open="(v: boolean) => (mappingOpen = v)">
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>{{ mappingEditing ? t('provider.editMapping') : t('provider.addMapping') }}</DialogTitle>
        </DialogHeader>
        <form @submit.prevent="submitMapping">
          <FieldGroup>
            <!-- LAWRENCIUM_V1 D3(令④):先选实例,再选该实例内模型 -->
            <Field>
              <FieldLabel for="vm-instance">{{ t('provider.providerFilter') }}</FieldLabel>
              <Select
                :model-value="mappingInstanceId"
                @update:model-value="(v: unknown) => (mappingInstanceId = String(v))"
              >
                <SelectTrigger id="vm-instance" class="w-full">
                  <SelectValue :placeholder="t('provider.selectProvider')" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="i in instances" :key="i.id" :value="i.id">
                    <span class="inline-flex items-center gap-2">
                      <!-- DUBNIUM_V1 D3(令③):提供商实例 = 图标+名称,编号/ID 不上面 -->
                      <DriverIcon :icon-key="i.icon_key ?? null" :label="i.display_name" size="size-4" />
                      {{ i.display_name }}
                    </span>
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="vm-model-search">{{ t('provider.models') }}</FieldLabel>
              <Input
                id="vm-model-search"
                v-model="modelQuery"
                :placeholder="t('provider.searchModels')"
                autocomplete="off"
              />
              <Select
                :model-value="mappingForm.physical_model_id"
                :disabled="!mappingInstanceId || modelsLoading"
                @update:model-value="(v: unknown) => (mappingForm.physical_model_id = String(v))"
              >
                <SelectTrigger id="vm-pm" class="w-full">
                  <SelectValue :placeholder="t('provider.selectModel')" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="m in instanceModels" :key="m.id" :value="m.id">
                    <!-- DUBNIUM_V1 D3(令③):上游模型随行显自己的图标(XENON_V1 D12
                         同律;选择器内禁编号/ID) -->
                    <span class="inline-flex items-center gap-2">
                      <ModelIcon class="shrink-0" :name="m.vendor_model_id" :label="m.vendor_model_id" size="size-4" />
                      {{ m.vendor_model_id }}
                    </span>
                  </SelectItem>
                </SelectContent>
              </Select>
              <FieldDescription v-if="mappingInstanceId && !modelsLoading && instanceModels.length === 0">
                {{ t('provider.instanceModelsEmpty') }}
              </FieldDescription>
            </Field>
            <Field>
              <FieldLabel for="vm-weight">{{ t('virtualModels.routeColumnWeight') }}</FieldLabel>
              <!-- LANTHANUM D2(TG10):首道约束补齐(整数域,min=0;缺省 1) -->
              <NumberInput id="vm-weight" v-model="mappingForm.weight" :min="0" :step="1" />
            </Field>
            <Field>
              <FieldLabel for="vm-priority">{{ t('virtualModels.routeColumnPriority') }}</FieldLabel>
              <NumberInput id="vm-priority" v-model="mappingForm.priority" :min="0" :step="1" />
            </Field>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button type="button" variant="outline" @click="mappingOpen = false">{{ t('common.cancel') }}</Button>
            <Button type="submit" :disabled="mappingSubmitting">{{ mappingEditing ? t('common.save') : t('common.create') }}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
