<script setup lang="ts">
/**
 * RADIUM_V1 D7：上游模型面板（第八十七次业主令③⑥）。
 *
 * 唯一实现，两处消费：
 *  * 模型管理 `?view=upstream` → 全平台台账（可筛选提供商、含提供商列）；
 *  * 提供商详情 `/models` → 单提供商作用域（无提供商筛选器、无提供商列）。
 * 受控 `instanceId`（非路由一次性初值），宿主切换提供商时数据随动。
 *
 * FERMIUM_V1 D2/D3(令②③④)：目录能力位消费 —— 实时目录驱动 = 「获取模型列表」;
 * 无目录端点但声明内置快照 = 「导入内置模型」（快照源显式标注，禁谎报实时）；
 * 清理差集只对实时目录驱动开放（快照不是上游存在的证据）。
 * FERMIUM_V1 D5(令⑥)：管理能力 = **平台模型同档** —— `q` 模糊 + 服务端分页 +
 * 批量启停/删除（被引用拒删）+ 行内启停 + 复制名称 + 引用查看。
 */
import type { AcceptableValue } from '@/components/ui/select'
import { useTimeoutFn } from '@vueuse/core'
import { Copy, Download, Eraser, Network, Plus, SquarePen, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { computed, ref, watch } from 'vue'
import { providerInstancesApi } from '@/api'
import type { ProviderDriver, ProviderInstance, ProviderInstanceModel, UpstreamCatalogModel } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { t } from '@/locales'
import { providerName, upstreamModelTitle } from '@/lib/domain/driverLabels'
import { COL } from '@/lib/columns'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { PAGE_SIZE_DEFAULT, SEARCH_DEBOUNCE_MS } from '@/lib/list'
import { copyText } from '@/lib/copy'
import { groupCatalogModels, type CatalogGroup } from '@/lib/domain/catalog'
import { BatchToolbar, DriverIcon, FilterBar, KvRow, LoadingOverlay, MobileCard, MobileCardField, MobileCardList, ModelIcon, MultiSelectCombobox, PagerBar, RowActions, SearchInput, StackTable } from '@/lib/components'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { notifyError, notifySuccess, notifyWarn } from '@/lib/notify'
import { useUiStore } from '@/stores/ui'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

const props = withDefaults(defineProps<{ instanceId?: string | null }>(), {
  instanceId: null,
})

const ui = useUiStore()

const instancesHandle = useAsyncData(() => providerInstancesApi.list(1, 200), {
  arrayKey: 'provider_instances',
  queryKey: ['radium-provider-options'],
})
const instances = computed<ProviderInstance[]>(() => instancesHandle.data.value?.provider_instances ?? [])

/** FERMIUM_V1 D2/D3(令②③④):驱动目录能力单源 —— 获取按钮按声明渲染
 *  (list_models=false 且声明内置快照 ⇒ 「导入内置模型」;两者皆无 ⇒ 无获取入口),
 *  清理差集只对实时目录驱动开放(快照不是上游存在的证据)。 */
const driversHandle = useAsyncData(() => providerInstancesApi.drivers(), {
  staleTime: Infinity,
  gcTime: Infinity,
})
const drivers = computed<ProviderDriver[]>(() => driversHandle.data.value ?? [])
const effectiveDriver = computed<ProviderDriver | null>(() => {
  const name = instances.value.find(i => i.id === effectiveInstance.value)?.driver_name
  return name ? drivers.value.find(d => d.name === name) ?? null : null
})
const canFetchLive = computed(() => effectiveDriver.value?.capabilities?.list_models === true)
const hasBuiltinSnapshot = computed(() => effectiveDriver.value?.catalog_source === 'builtin_snapshot')

/** 全局视图的本地筛选（'' = 全部）；单提供商视图恒等于宿主 id。 */
const filterInstance = ref('')
const effectiveInstance = computed<string | null>(() =>
  props.instanceId ?? (filterInstance.value === '' ? null : filterInstance.value),
)

// ---- FERMIUM_V1 D5(令⑥):平台模型同档 —— 搜索(300ms 防抖,useTimeoutFn 随
//      作用域停表,HS-08 同律)+ 服务端分页(页幅 = ui.listPageSize 偏好单源) ----
const page = ref(1)
const pageSize = computed({
  get: () => ui.listPageSize,
  set: (v: number) => {
    ui.listPageSize = v
    page.value = 1
  },
})
const searchQuery = ref('')
const searchDebounced = ref('')
const searchDebounce = useTimeoutFn(() => {
  searchDebounced.value = searchQuery.value.trim()
  page.value = 1
}, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(searchQuery, () => searchDebounce.start())

const modelsHandle = useAsyncData(signal =>
  providerInstancesApi.instanceModels(
    effectiveInstance.value ?? undefined,
    {
      page: page.value,
      page_size: pageSize.value,
      q: searchDebounced.value === '' ? undefined : searchDebounced.value,
    },
    signal,
  ),
)
const models = computed<ProviderInstanceModel[]>(() => modelsHandle.data.value?.instance_models ?? [])
const total = computed(() => modelsHandle.data.value?.total ?? 0)

watch([effectiveInstance, searchDebounced], () => {
  page.value = 1
  void modelsHandle.run()
})

// ---- FERMIUM_V1 D5(令⑥):批量管理(翻页不清空选择;批量成功后清空 + 重取) ----
type BatchOp = 'enable' | 'disable' | 'delete'
const batch = useBatchSelection(() => models.value.map(m => m.id))
const batchBusy = ref(false)

async function runBatch(op: BatchOp) {
  // 批量 Set 是 number|string 双态公共件;本面板 id 恒为 string(uid),String 归一无损
  const ids = Array.from(batch.selected.value, String)
  if (ids.length === 0) return
  const ok = await useConfirm().ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r = op === 'delete'
      ? await providerInstancesApi.batchInstanceModels({ action: 'delete', ids })
      : await providerInstancesApi.batchInstanceModels({ action: 'set_active', ids, is_active: op === 'enable' })
    if (op === 'delete') {
      // 令⑩:批量删除 = 级联删路由腿(不再有「被引用跳过」档)
      notifySuccess('provider.batchDeleteDone', { deleted: r.deleted ?? 0, skipped: 0 })
    }
    else {
      notifySuccess('provider.batchToggleDone', { updated: r.updated ?? 0 })
    }
    batch.clear()
    await modelsHandle.run()
    await instancesHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

/** 行内启停 busy(RECTIFY_V1 D6 单行位) */
const statusBusy = ref<string | null>(null)

async function toggleRow(row: ProviderInstanceModel, next: boolean) {
  statusBusy.value = row.id
  try {
    const updated = await providerInstancesApi.updateInstanceModel(row.id, { is_active: next })
    modelsHandle.patchItem<ProviderInstanceModel>(m => m.id === row.id, m => ({ ...m, is_active: updated.is_active }))
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    statusBusy.value = null
  }
}

/** FERMIUM_V1 D5(令⑥):行菜单复制模型名称(反馈单源 = copyText,TH-01a 同律)。 */
async function copyModelName(row: ProviderInstanceModel) {
  await copyText(row.vendor_model_id)
}

// ---- BERKELIUM_V1 D10(第九十四次业主令⑩):恢复「获取列表 → 勾选添加 →
//    清理不存在」三件套(TOPAZ D4 + STRONTIUM 令⑧ 语义,经 RADON 重铸未随迁)。
//    全量导入并入「全选所有 + 添加选中」(单一门),旧一键全导按钮退役。 ──
const previewOpen = ref(false)
const previewBusy = ref(false)
const bindBusy = ref(false)
const cleanupBusy = ref(false)
const previewModels = ref<UpstreamCatalogModel[]>([])
const previewExisting = ref<string[]>([])
const selectedModels = ref<string[]>([])

const previewGroups = computed<CatalogGroup[]>(() =>
  groupCatalogModels(previewModels.value.map(m => m.name)),
)

// CALIFORNIUM_V1 D3(令③ / CF-10)建;UNTRITRIUM 批2 令⑦改判:获取失败 = 显式错误卡(禁重试钮)——
// 实时契约下远端失败/空集即失败;FERMIUM_V1 D2 改判:驱动声明内置快照时
// 后端显式降级(source=snapshot + 原始错误码),前端降级呈现,禁伪装成实时。
const previewError = ref(false)
/** FERMIUM_V1 D2:预览目录来源与降级详情('' = 未取)。 */
const previewSource = ref<'live' | 'snapshot' | ''>('')
const previewDegraded = ref(false)
const previewErrorCode = ref('')

async function openPreview(): Promise<void> {
  if (effectiveInstance.value == null || previewBusy.value) return
  previewBusy.value = true
  previewError.value = false
  previewSource.value = ''
  previewDegraded.value = false
  previewErrorCode.value = ''
  previewOpen.value = true
  previewModels.value = []
  previewExisting.value = []
  selectedModels.value = []
  try {
    const res = await providerInstancesApi.previewCatalog(effectiveInstance.value)
    previewModels.value = res.models
    previewExisting.value = res.existing
    previewSource.value = res.source ?? 'live'
    previewDegraded.value = res.degraded === true
    previewErrorCode.value = res.error?.code ?? ''
  }
  catch (e) {
    // 显式错误态:弹层内呈现「上游不可达/不支持」错误卡,禁伪装成空目录
    previewError.value = true
    notifyError(e)
  }
  finally {
    previewBusy.value = false
  }
}

/** 勾选添加:只创建所选且本地不存在者;已存在行置灰不可反选(价格不被覆盖)。 */
async function bindSelected(): Promise<void> {
  if (effectiveInstance.value == null || selectedModels.value.length === 0 || bindBusy.value) return
  bindBusy.value = true
  try {
    const res = await providerInstancesApi.bindCatalogModels(effectiveInstance.value, selectedModels.value)
    notifySuccess('provider.catalogBindDone', { created: res.created })
    previewOpen.value = false
    await modelsHandle.run()
    await instancesHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    bindBusy.value = false
  }
}

/** 清理不存在:两段式 —— 差集预检清单确认后 apply（stale 全删，含被映射引用者）。 */
async function cleanupStale(): Promise<void> {
  if (effectiveInstance.value == null || cleanupBusy.value) return
  cleanupBusy.value = true
  try {
    const pre = await providerInstancesApi.cleanupCatalogModels(effectiveInstance.value, false)
    if (pre.stale.length === 0) {
      notifyWarn('provider.catalogCleanupNone')
      return
    }
    // COPERNICIUM_V1 S03(G10-T2):清单预览分隔符用语言中性逗号(原硬编码顿号
    // 「、」是 zh 专用标点;非 · 融合标记,V29 合规;slug 清单非自然语句,零翻译需求)。
    const preview = pre.stale.slice(0, 8).join(', ') + (pre.stale.length > 8 ? '…' : '')
    const ok = await useConfirm().ask({
      title: t('provider.catalogCleanupTitle'),
      body: t('provider.catalogCleanupBody', { n: pre.stale.length, models: preview }),
      confirmText: t('provider.catalogCleanup'),
      destructive: true,
    })
    if (!ok) return
    const done = await providerInstancesApi.cleanupCatalogModels(effectiveInstance.value, true)
    notifySuccess('provider.catalogCleanupDone', { deleted: done.deleted })
    await modelsHandle.run()
    await instancesHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    cleanupBusy.value = false
  }
}

// ---- FERMIUM_V1 D5(令⑥ / Q-7 A):引用查看(行菜单 → 平台模型清单弹层) ----
const referencesOpen = ref(false)
const referencesBusy = ref(false)
const referencesFor = ref<ProviderInstanceModel | null>(null)
const references = ref<Array<{ virtual_model_id: number, virtual_model_name: string }>>([])

async function openReferences(row: ProviderInstanceModel): Promise<void> {
  referencesFor.value = row
  references.value = []
  referencesOpen.value = true
  referencesBusy.value = true
  try {
    const res = await providerInstancesApi.instanceModelReferences(row.id)
    references.value = res.references
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    referencesBusy.value = false
  }
}

async function remove(row: ProviderInstanceModel) {
  const ok = await useConfirm().ask({
    title: t('provider.deleteModelTitle'),
    body: row.referenced_by > 0 ? t('provider.deleteModelReferencedBody', { count: row.referenced_by }) : undefined,
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await providerInstancesApi.removeInstanceModel(row.id)
    notifySuccess('common.deleteSuccess')
    await modelsHandle.run()
    await instancesHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
}

const dialogOpen = ref(false)
const editing = ref<ProviderInstanceModel | null>(null)
const submitting = ref(false)
const form = ref({
  instance_id: '',
  vendor_model_id: '',
  // NOBELIUM_V1 D3:上游模型零参数 —— 唯一可编辑位 = 启停(展示名/上下文已退役)
  is_active: true,
})

function openCreate() {
  const preset = effectiveInstance.value ?? instances.value[0]?.id ?? ''
  editing.value = null
  form.value = { instance_id: preset, vendor_model_id: '', is_active: true }
  dialogOpen.value = true
}

function openEdit(row: ProviderInstanceModel) {
  editing.value = row
  form.value = {
    instance_id: row.instance_id,
    vendor_model_id: row.vendor_model_id,
    is_active: row.is_active,
  }
  dialogOpen.value = true
}

async function submit() {
  if (!form.value.instance_id || !form.value.vendor_model_id.trim()) return
  submitting.value = true
  try {
    if (editing.value) {
      await providerInstancesApi.updateInstanceModel(editing.value.id, {
        is_active: form.value.is_active,
      })
    }
    else {
      await providerInstancesApi.createInstanceModel(form.value.instance_id, {
        vendor_model_id: form.value.vendor_model_id.trim(),
        is_active: form.value.is_active,
      })
    }
    dialogOpen.value = false
    notifySuccess(editing.value ? 'common.updateSuccess' : 'common.createSuccess')
    await modelsHandle.run()
    await instancesHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    submitting.value = false
  }
}

function instanceLabel(id: string): string {
  // COPERNICIUM_V1 S03(G10-T2):未命中回落空串而非裸 uid —— 专业 ID(`pi_<uuid>`)
  // 不上画面(DUBNIUM D4 纪律);身份由相邻 `instance_slug` 列承载,零信息丢失。
  return providerName(instances.value.find(i => i.id === id))
}
</script>

<template>
  <Card>
    <CardContent class="flex flex-col gap-3 pt-6">
      <!-- UNHEXBIUM W1(令①):筛选行唯一容器 = FilterBar;尺寸一律官方缺省档 -->
      <FilterBar>
        <Select
          v-if="instanceId == null"
          :model-value="filterInstance === '' ? 'all' : filterInstance"
          @update:model-value="(v: AcceptableValue) => {
            filterInstance = v === 'all' ? '' : String(v)
          }"
        >
          <SelectTrigger class="w-full sm:w-56" :aria-label="t('provider.providerFilter')">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="all" class="text-xs">{{ t('provider.allProviders') }}</SelectItem>
            <!-- LANTHANUM D10(TG12「所有提供商展示位置显示驱动图标」):实例筛选下拉
                 挂 DriverIcon(与 CredentialsPage/映射对话框同构位同款,呈现律 V248) -->
            <SelectItem v-for="i in instances" :key="i.id" :value="i.id" class="text-xs">
              <span class="flex items-center gap-2">
                <DriverIcon :icon-key="i.icon_key ?? null" :label="providerName(i)" size="size-4" />
                {{ providerName(i) }}
              </span>
            </SelectItem>
          </SelectContent>
        </Select>
        <!-- FERMIUM_V1 D5(令⑥):搜索框(平台模型同款,300ms 防抖服务端 q) -->
        <SearchInput
          v-model="searchQuery"
          :placeholder="t('provider.modelsSearchPlaceholder')"
          testid="upstream-models-search"
          width="w-full sm:w-56"
        />
        <template #actions>
        <!-- SEABORGIUM_V1 D10(令⑩):独立刷新按钮移除(目录随能力位/搜索自动更新) -->
        <!-- FERMIUM_V1 D2/D3(令②③④):能力位消费 —— 实时目录驱动 = 「获取模型
             列表」;无目录端点但声明内置快照 = 「导入内置模型」;两者皆无 = 无
             获取入口(手动添加是唯一路径,409 语义保持)。 -->
        <Button
          v-if="effectiveInstance != null && (canFetchLive || hasBuiltinSnapshot)"
          variant="outline"
          :disabled="previewBusy"
          data-testid="upstream-catalog-fetch"
          @click="openPreview"
        >
          <MorphIcon :icon="Download" reducedMotion="user" data-icon="inline-start" />
          {{ canFetchLive ? t('provider.catalogFetch') : t('provider.catalogImportBuiltin') }}
        </Button>
        <!-- LANTHANUM D6(TG11)改判 WO-123 令⑧(业主):清理失效与「获取模型列表/
             添加模型」同风格(outline sm 文本钮)。tooltip 错位根修:v-if 挂在
             AppTooltip 整体上 —— 旧形态写在 as-child 槽内,首渲染(models 未到)
             时触发器无子元素,锚点退化成「添加模型」旁的占位,浮层钉错位。 -->
        <AppTooltip
          v-if="effectiveInstance != null && canFetchLive && models.length > 0"
          :label="t('provider.catalogCleanup')"
        >
          <Button
            variant="outline"
            :disabled="cleanupBusy"
            data-testid="upstream-catalog-cleanup"
            :aria-label="t('provider.catalogCleanup')"
            @click="cleanupStale"
          >
            <MorphIcon :icon="Eraser" reducedMotion="user" data-icon="inline-start" />
            {{ t('provider.catalogCleanup') }}
          </Button>
        </AppTooltip>
        <Button :disabled="instances.length === 0" @click="openCreate">
          <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
          {{ t('provider.addModel') }}
        </Button>
        </template>
      </FilterBar>

      <BatchToolbar
        v-if="modelsHandle.phase.value === 'ready'"
        :count="batch.count.value"
        :busy="batchBusy"
        @action="runBatch"
        @clear="batch.clear()"
      />
      <TablePanelSkeleton
        v-if="!modelsHandle.loadedOnce.value && modelsHandle.phase.value === 'loading'"
        bare
        :gap="3"
        :rows="PAGE_SIZE_DEFAULT"
        :toolbar="false"
      />
      <!-- BERKELIUM D8(令⑦):错误与空态分因(失败不得伪装成「暂无模型」) -->
      <Empty v-else-if="modelsHandle.phase.value === 'error'">
        <EmptyHeader>
          <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <Empty v-else-if="modelsHandle.phase.value === 'empty'">
        <EmptyHeader>
          <EmptyTitle>{{ t('provider.modelsEmpty') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <!-- MENDELEVIUM_V1 D4(令⑦):表就绪 = 模型 ∧ 实例双源合取
           (提供商列/筛选依赖 instancesHandle;旧形先出表头后补实例列)。 -->
      <TablePanelSkeleton
        v-else-if="!instancesHandle.loadedOnce.value"
        bare
        :gap="0"
        :rows="5"
        :toolbar="false"
        :pager="false"
      />
      <StackTable v-else :caption="t('provider.modelsTitle')">
        <template #mobile>
          <MobileCardList :rows="models">
            <MobileCard
              v-for="row in models"
              :key="row.id"
              :title="upstreamModelTitle(row)"
              :testid="`upstream-model-mobile-${row.id}`"
              :selected="batch.selected.value.has(row.id)"
            >
              <template #leading>
                <Checkbox
                  :model-value="batch.selected.value.has(row.id)"
                  :aria-label="t('batch.selected', { n: row.id })"
                  class="mt-0.5"
                  @update:model-value="() => batch.toggle(row.id)"
                />
                <ModelIcon class="mt-0.5 shrink-0" :name="row.vendor_model_id" :model-vendor-key="row.model_vendor" size="size-4" />
              </template>
              <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                <MobileCardField v-if="instanceId == null" :label="t('provider.providerFilter')" span="full">
                  <span class="flex items-center gap-1.5">
                    <DriverIcon :icon-key="row.instance_icon_key ?? null" :label="row.instance_display_name ?? ''" size="size-4" />
                    <span class="text-sm">{{ row.instance_display_name ?? instanceLabel(row.instance_id) }}</span>
                    <span class="font-mono text-xs text-muted-foreground">{{ row.instance_slug }}</span>
                  </span>
                </MobileCardField>
                <MobileCardField :label="t('provider.referencedBy')">
                  <span class="tabular-nums">{{ row.referenced_by }}</span>
                </MobileCardField>
                <MobileCardField :label="t('provider.vendorModelId')" span="full" mono>
                  {{ row.vendor_model_id }}
                </MobileCardField>
              </div>
              <template #actions>
                <Switch
                  :model-value="row.is_active"
                  :disabled="statusBusy === row.id"
                  :aria-label="t('provider.status')"
                  :data-testid="`upstream-model-active-${row.id}`"
                  @update:model-value="(v: boolean) => toggleRow(row, v)"
                />
                <RowActions :items="[
                  { key: 'edit', label: t('common.edit'), icon: SquarePen, onSelect: () => openEdit(row) },
                  { key: 'copy', label: t('common.copy'), icon: Copy, onSelect: () => copyModelName(row) },
                  { key: 'references', label: t('provider.viewReferences'), icon: Network, onSelect: () => openReferences(row) },
                  { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => remove(row) },
                ]" />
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
            <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('provider.vendorModelId') }}</TableHead>
            <TableHead v-if="instanceId == null" :class="COL.text.cls" data-col-display="multi">{{ t('provider.providerFilter') }}</TableHead>
            <TableHead :class="COL.num.cls" data-col-display="metric" data-col-priority="secondary">{{ t('provider.referencedBy') }}</TableHead>
            <TableHead :class="COL.badge.cls" data-col-display="control" data-col-kind="state">{{ t('provider.status') }}</TableHead>
            <TableHead :class="COL.action.cls" />
          </TableRow>
        </TableHeader>
        <TableBody>
          <!-- NEXUS_V2 D7 同律(FERMIUM_V1 D5):行级 v-memo,勾选切换只重渲受影响行 -->
          <TableRow
            v-for="row in models"
            :key="row.id"
            v-memo="[row, batch.selected.value.has(row.id), statusBusy === row.id]"
          >
            <TableCell :class="COL.check.cls">
              <Checkbox
                :model-value="batch.selected.value.has(row.id)"
                :aria-label="t('batch.selected', { n: row.id })"
                @update:model-value="() => batch.toggle(row.id)"
              />
            </TableCell>
            <TableCell :class="COL.name.cls">
              <span class="flex min-w-0 items-center gap-2">
                <!-- NOBELIUM D4:模型身份图标(MENDELEVIUM 前为静态 Boxes,非法冒充) -->
                <ModelIcon
                  class="shrink-0"
                  :name="row.vendor_model_id"
                  :model-vendor-key="row.model_vendor"
                  size="size-4"
                />
                <span class="min-w-0">
                  <span class="block truncate text-sm font-medium">{{ upstreamModelTitle(row) }}</span>
                </span>
              </span>
            </TableCell>
            <TableCell v-if="instanceId == null" :class="COL.text.cls">
              <!-- COPERNICIUM_V1 S03(G10-T1,令⑭):提供商身份位挂 DriverIcon(呈现律
                   V248);图标键随行自带 = 后端 `instance_icon_key`(V52 行数据自证,
                   禁前端反查渠道字典) -->
              <span class="flex items-center gap-1.5">
                <DriverIcon :icon-key="row.instance_icon_key ?? null" :label="row.instance_display_name ?? ''" size="size-4" />
                <span class="text-sm">{{ row.instance_display_name ?? instanceLabel(row.instance_id) }}</span>
              </span>
              <span class="ml-1 font-mono text-xs text-muted-foreground">{{ row.instance_slug }}</span>
            </TableCell>
            <TableCell :class="COL.num.cls">{{ row.referenced_by }}</TableCell>
            <TableCell :class="COL.badge.cls">
              <!-- FERMIUM_V1 D5(令⑥):行内启停(平台模型同款;busy 单行位) -->
              <Switch
                :model-value="row.is_active"
                :disabled="statusBusy === row.id"
                :aria-label="t('provider.status')"
                :data-testid="`upstream-model-active-${row.id}`"
                @update:model-value="(v: boolean) => toggleRow(row, v)"
              />
            </TableCell>
            <TableCell :class="COL.action.cls">
              <RowActions :items="[
                { key: 'edit', label: t('common.edit'), icon: SquarePen, onSelect: () => openEdit(row) },
                { key: 'copy', label: t('common.copy'), icon: Copy, onSelect: () => copyModelName(row) },
                { key: 'references', label: t('provider.viewReferences'), icon: Network, onSelect: () => openReferences(row) },
                { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => remove(row) },
              ]"
/>
            </TableCell>
          </TableRow>
        </TableBody>
      </StackTable>
      <!-- FERMIUM_V1 D5(令⑥):服务端分页(与平台模型 PagerBar 同式) -->
      <div
        v-if="models.length > 0"
        class="mt-2"
      >
        <PagerBar
          v-model:page="page"
          v-model:page-size="pageSize"
          :total="total"
          @update:page="modelsHandle.run"
          @update:page-size="modelsHandle.run"
        />
      </div>

      <Dialog :open="dialogOpen" @update:open="(v: boolean) => (dialogOpen = v)">
        <DialogContent :class="DIALOG_WIDTH.lg">
          <DialogHeader>
            <DialogTitle>{{ editing ? t('provider.editModel') : t('provider.addModel') }}</DialogTitle>
          </DialogHeader>
          <form @submit.prevent="submit">
            <FieldGroup>
              <!-- WO-123 令⑦:单实例视图(宿主页受控 instanceId)手动添加不得再选
                   提供商 —— 上下文已锁定;全局视图保留选择。 -->
              <Field v-if="instanceId == null">
                <FieldLabel for="up-provider">{{ t('provider.providerFilter') }}</FieldLabel>
                <Select
                  :model-value="form.instance_id"
                  :disabled="!!editing"
                  @update:model-value="(v: unknown) => (form.instance_id = String(v))"
                >
                  <SelectTrigger id="up-provider" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <!-- COPERNICIUM_V1 S03(G10-T1,令⑭):编辑/映射对话框实例下拉挂
                         DriverIcon(呈现律 V248;与同文件筛选下拉 :405 同构位同款) -->
                    <SelectItem v-for="i in instances" :key="i.id" :value="i.id">
                      <span class="flex items-center gap-2">
                        <DriverIcon :icon-key="i.icon_key ?? null" :label="providerName(i)" size="size-4" />
                        {{ providerName(i) }}
                      </span>
                    </SelectItem>
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel for="up-vendor" required>{{ t('provider.vendorModelId') }}</FieldLabel>
                <Input id="up-vendor" v-model="form.vendor_model_id" :disabled="!!editing" required />
              </Field>
              <Field>
                <FieldLabel for="up-active">{{ t('provider.active') }}</FieldLabel>
                <Switch id="up-active" v-model="form.is_active" />
              </Field>
            </FieldGroup>
            <DialogFooter class="mt-6">
              <Button type="button" variant="outline" @click="dialogOpen = false">{{ t('common.cancel') }}</Button>
              <Button type="submit" :disabled="submitting">{{ editing ? t('common.save') : t('common.create') }}</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <!-- FERMIUM_V1 D5(令⑥ / Q-7 A):引用查看弹层(被哪些平台模型引用) -->
      <Dialog v-model:open="referencesOpen">
        <DialogContent :class="DIALOG_WIDTH.md" data-testid="upstream-model-references">
          <DialogHeader>
            <DialogTitle>{{ t('provider.viewReferences') }}</DialogTitle>
            <DialogDescription>
              {{ referencesFor ? upstreamModelTitle(referencesFor) : '' }}
            </DialogDescription>
          </DialogHeader>
          <div v-if="referencesBusy" class="py-6">
            <Skeleton class="h-9 w-full" />
          </div>
          <div v-else-if="references.length > 0" class="flex flex-col gap-1 text-sm">
            <!-- V28:名值行走 KvRow 单源(禁手写 justify-between 名值行) -->
            <KvRow
              v-for="r in references"
              :key="r.virtual_model_id"
              :label="r.virtual_model_name"
            >
              <span class="font-mono text-xs text-muted-foreground">#{{ r.virtual_model_id }}</span>
            </KvRow>
          </div>
          <p v-else class="py-6 text-center text-sm text-muted-foreground">
            {{ t('provider.referencesEmpty') }}
          </p>
          <DialogFooter>
            <Button variant="outline" @click="referencesOpen = false">{{ t('common.close') }}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <!-- CALIFORNIUM_V1 D3(令③ / CF-08 改名「获取模型列表」):获取 = 纯实时
           (失败显式错误卡)→ 勾选添加(已添加置灰 + 全选所有跨组);
           FERMIUM_V1 D2/D3:快照源显式标注(降级/内置双态) -->
      <Dialog v-model:open="previewOpen">
        <!-- 实时契约错误态:远端失败即显式失败(Q-3 A);UNTRITRIUM 批2 令⑦:仅关闭出口 -->
        <DialogContent v-if="previewError" :class="DIALOG_WIDTH.lg" data-testid="preview-error">
          <DialogHeader>
            <DialogTitle>{{ t('provider.catalogFetchTitle') }}</DialogTitle>
          </DialogHeader>
          <div class="py-6 text-center text-sm text-muted-foreground">
            {{ t('provider.catalogFetchFailed') }}
          </div>
          <DialogFooter>
            <Button variant="outline" @click="previewOpen = false">{{ t('common.close') }}</Button>
          </DialogFooter>
        </DialogContent>
        <DialogContent v-else :class="DIALOG_WIDTH.lg" data-testid="upstream-catalog-dialog">
          <DialogHeader>
            <DialogTitle>{{ t('provider.catalogFetchTitle') }}</DialogTitle>
          </DialogHeader>
          <!-- FERMIUM_V1 D2/D3:快照源显式标注(降级 = 实时失败 + 原始错误;
               权威 = 驱动无目录端点,快照即真值)。禁把快照谎报为实时。 -->
          <Alert
            v-if="previewSource === 'snapshot' && previewDegraded"
            variant="warning"
            class="px-3 py-2 text-xs"
            data-testid="upstream-catalog-degraded"
          >
            <AlertDescription>
              <p>{{ t('provider.catalogDegradedWarning') }}</p>
              <p v-if="previewErrorCode" class="mt-1 font-mono">({{ previewErrorCode }})</p>
            </AlertDescription>
          </Alert>
          <p
            v-else-if="previewSource === 'snapshot'"
            class="text-xs text-muted-foreground"
            data-testid="upstream-catalog-builtin"
          >
          </p>
          <div v-if="previewBusy" class="py-6">
            <Skeleton class="h-9 w-full" />
          </div>
          <template v-else>
            <MultiSelectCombobox
              v-if="previewModels.length > 0"
              v-model="selectedModels"
              :groups="previewGroups"
              :disabled-keys="previewExisting"
              :label="t('provider.catalogFetchTitle')"
              :placeholder="t('provider.catalogFetchTitle')"
            />
            <p v-else class="py-6 text-center text-sm text-muted-foreground">
              {{ t('provider.catalogEmpty') }}
            </p>
          </template>
          <DialogFooter>
            <Button variant="outline" @click="previewOpen = false">{{ t('common.cancel') }}</Button>
            <Button
              :disabled="previewBusy || bindBusy || selectedModels.length === 0"
              data-testid="upstream-catalog-bind"
              @click="bindSelected"
            >
              {{ t('provider.catalogAddSelected', { n: selectedModels.length }) }}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <LoadingOverlay :active="modelsHandle.loadedOnce.value && modelsHandle.phase.value === 'loading'" />
    </CardContent>
  </Card>
</template>
