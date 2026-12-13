<script setup lang="ts">
/**
 * 提供商实例管理(RADIUM_V1 D4;**DUBNIUM_V1 D5(第一百零二次业主令⑤)改判**)。
 *
 * 旧形态(RADIUM D3 业主令背书):卡片网格 → 三面(配置/上游模型/凭证)。
 * 本令要求「提供商实例界面要求使用和其他界面一样的表格列表来实现」⇒
 * 台账 = 全站唯一表格宿主 `StackTable`(窄容器键值卡自动降级,全站既有机制):
 *   * 行 = 提供商(DriverIcon+名)/ 驱动 / 协议 / 上游模型数 / 凭证数 /
 *     接收凭证(行内 Switch,AMERICIUM D8 语义原样)/ 更多(RowActions 菜单);
 *   * `ProviderCard` 同批退役(卡面事实入列,动作四项原样入 RowActions ——
 *     FERMIUM_V1 令⑤业主逐字序不变);
 *   * 三面路由不变;新建走独立页面(D6 口径不变)。
 */
import { Plus } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { providerInstancesApi, batchApi } from '@/api'
import type { BatchOp, BatchResult, ProviderDriver, ProviderInstance } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { useTabView } from '@/composables/useTabView'
import { ProviderCredentialsPanel } from '@/lib/components'
import { driverName } from '@/lib/domain/driverLabels'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { t } from '@/locales'
import { protocolLabel } from '@/lib/domain/protocolLabels'
import { LoadingOverlay, MobileCard, MobileCardField, MobileCardList, PageHeader, PagerBar, RowActions, BatchToolbar, FilterBar, TablePanelSkeleton } from '@/lib/components'
import { DriverIcon } from '@/lib/components'
import { StatusSwitchCell, VisibilityCell } from '@/lib/components'
import { COL } from '@/lib/columns'
import { useUiStore } from '@/stores/ui'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { Boxes, Check, ChevronsUpDown, KeyRound, Pencil, Trash2 } from 'lucide'
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Checkbox } from '@/components/ui/checkbox'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { StackTable } from '@/lib/components'

const router = useRouter()
const route = useRoute()
// LANTHANUM D9:双 Tab 同界面视图(?view=instances|credentials 镜像;TC-08 useTabView 唯一实现)
const TABS = ['instances', 'credentials'] as const
const { tab } = useTabView(TABS, 'instances')
/** LAWRENCIUM_V1 D3(令⑥):创建回流高亮的新实例 id(`?created=<id>`)。
 *  DUBNIUM_V1 D4:实例 id = 专业 ID(`pi_<uuidv7>`);null = 无回流票据。 */
const createdId = computed(() => {
  const raw = route.query.created
  return typeof raw === 'string' && raw !== '' ? raw : null
})
const ui = useUiStore()
const page = ref(1)
/** 每页条数 = 全局偏好单源（NIOBIUM D2/V119：页面不得自持第二份分页尺寸状态）。 */
const pageSize = computed({
  get: () => ui.listPageSize,
  set: (v: number) => { ui.listPageSize = v; page.value = 1 },
})

const driversHandle = useAsyncData(() => providerInstancesApi.drivers(), { staleTime: Infinity, gcTime: Infinity })
const drivers = computed<ProviderDriver[]>(() => driversHandle.data.value ?? [])
const driverOf = (name: string) => drivers.value.find(d => d.name === name)

// WO-118 令⑦:实例列表按驱动筛选(服务端 driver 参数;变更重置页码并立即重取)。
// UNHEXTRIUM W7：`all` 是前端哨兵，不得直传后端（旧形态 `driver=all` ⇒ 空列表）。
const driverFilter = ref('all')
const driverSearchOpen = ref(false)
watch(driverFilter, () => { page.value = 1; void listHandle.run() })
const driverFilterLabel = computed(() => driverFilter.value === 'all'
  ? t('provider.allDrivers')
  : (driverName(driverOf(driverFilter.value)) || driverFilter.value))
function pickDriver(name: string) {
  driverFilter.value = name
  driverSearchOpen.value = false
}

const listHandle = useAsyncData(
  () => providerInstancesApi.list(
    page.value,
    pageSize.value,
    driverFilter.value === 'all' ? undefined : driverFilter.value,
  ),
  { arrayKey: 'provider_instances', queryKey: ['radium-providers'] },
)
const rows = computed<ProviderInstance[]>(() => listHandle.data.value?.provider_instances ?? [])
const total = computed(() => listHandle.data.value?.total ?? 0)

/** WO-165 令⑧:实例启停状态(与可见性并列的列表指标)。 */
const activeBusy = ref<string | null>(null)
/** 可见性行内切换 busy(与凭证管理面同款行内 Select)。 */
const visibilityBusy = ref<string | null>(null)

async function toggleVisibility(row: ProviderInstance, isPublic: boolean) {
  if ((row.is_public ?? true) === isPublic) return
  visibilityBusy.value = row.id
  try {
    await providerInstancesApi.update(row.id, { is_public: isPublic })
    await listHandle.applySnapshot<ProviderInstance>(
      item => item.id === row.id,
      item => ({ ...item, is_public: isPublic }),
    )
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
    await listHandle.run()
  }
  finally {
    visibilityBusy.value = null
  }
}

async function toggleActive(row: ProviderInstance, next: boolean) {
  activeBusy.value = row.id
  try {
    await providerInstancesApi.update(row.id, { is_active: next })
    await listHandle.applySnapshot<ProviderInstance>(
      item => item.id === row.id,
      item => ({ ...item, is_active: next }),
    )
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
    await listHandle.run()
  }
  finally {
    activeBusy.value = null
  }
}

async function remove(row: ProviderInstance) {
  const hasDependents = (row.model_count ?? 0) > 0
  const ok = await useConfirm().ask({
    title: t('provider.deleteTitle'),
    body: hasDependents ? t('provider.deleteForceBody') : t('provider.deleteBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    const r = await providerInstancesApi.remove(row.id)
    notifySuccess('provider.deleteDone', { count: r.routes_removed ?? 0 })
    await listHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
}

/**
 * SEABORGIUM_V1 D7(令⑦):多选管理 —— 对齐用户管理/兑换码台账的批量范式
 * (useBatchSelection + BatchToolbar + 表头全选 + 行 Checkbox + 行级 v-memo)。
 * 批量端点复用既有 `POST /admin/channels/batch`(渠道 = 提供商实例,启停/删除,
 * 删除仍受引用保护 = 有上游模型的项报失败而非误删)。
 */
const batch = useBatchSelection(() => rows.value.map(r => r.id))
const batchBusy = ref(false)
async function runBatch(op: BatchOp) {
  const ids = [...batch.selected.value]
  if (ids.length === 0) return
  const ok = await useConfirm().ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r: BatchResult = await batchApi.batch('channels', ids, op)
    notifyBatchResult(r)
    for (const item of r.results.filter(x => !x.ok)) {
      notifyErrorText(batchErrorLabel(item.id, item.error))
    }
    await listHandle.run()
    batch.clear()
    batch.syncVisible()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

/**
 * WO-120 令①:菜单四项序改判 = 凭证管理、模型管理、编辑、删除（覆盖
 * FERMIUM D4 的「编辑、删除、模型管理、凭证管理」逐字序）。
 * 三面入口单源 = 本菜单(卡片网格退役后语义原样平移入表格行动作列)。
 */
function actionsOf(row: ProviderInstance) {
  const credentialsTo = `/console/providers/${row.id}/credentials`
  const configTo = `/console/providers/${row.id}/config`
  const modelsTo = `/console/providers/${row.id}/models`
  return [
    { key: 'credentials', label: t('provider.credentialManagement'), icon: KeyRound, onSelect: () => { void router.push(credentialsTo) } },
    { key: 'models', label: t('provider.modelManagement'), icon: Boxes, onSelect: () => { void router.push(modelsTo) } },
    { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => { void router.push(configTo) } },
    { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => { void remove(row) } },
  ]
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('provider.title')" :subtitle="t('provider.subtitle')" />

    <!-- LANTHANUM_V1 D9(WO-110 TG12,Q-2 业主拍板「列表页双 Tab」):页顶 Tab
         「提供商实例 | 凭证」—— 实例 Tab 维持 DUBNIUM D5 表格台账;凭证 Tab =
         `ProviderCredentialsPanel` 全平台审核态(instanceId 缺省 = 跨实例筛选 +
         粘贴创建,件头在册双消费形态之二)。Tab = 同界面视图(useTabView `?view=`
         镜像,TC-06/TC-08 合规);实例详情三面独立页不回退(PROTACTINIUM D3)。 -->
    <Tabs v-model="tab" class="gap-6">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger class="h-9!" value="instances">{{ t('provider.tabProviders') }}</TabsTrigger>
        <TabsTrigger class="h-9!" value="credentials">{{ t('provider.tabCredentials') }}</TabsTrigger>
      </TabsList>
      <TabsContent value="instances">
    <!-- MENDELEVIUM_V1 D4(令⑦):板块就绪 = 列表 ∧ 驱动元数据双源合取。 -->
    <TablePanelSkeleton
      v-if="listHandle.phase.value === 'loading' || !driversHandle.loadedOnce.value"
      :gap="4"
    />
    <Card v-else-if="listHandle.phase.value === 'empty'">
      <CardContent class="py-12">
        <Empty>
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Plus" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('provider.empty') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button as-child size="sm">
              <RouterLink to="/console/providers/new">{{ t('provider.create') }}</RouterLink>
            </Button>
          </EmptyContent>
        </Empty>
      </CardContent>
    </Card>
    <!-- SEABORGIUM_V1 D7(令⑦):台账入 Card 容器 + 多选管理(check 列 + 表头全选 + BatchToolbar,
         对齐用户管理/兑换码台账范式;批量端点复用 `POST /admin/channels/batch`)。 -->
    <Card v-else data-testid="provider-table">
      <CardContent class="flex flex-col gap-4">
        <!-- WO-118 令⑦:按驱动筛选(单源 = 驱动注册表;变更重置页码,服务端过滤) -->
        <!-- 驱动筛选 = 可搜索单选(Popover+Command;驱动数增长时按名/标识过滤) -->
        <FilterBar>
          <Popover v-model:open="driverSearchOpen">
            <PopoverTrigger as-child>
              <!-- eslint-disable-next-line vuejs-accessibility/role-has-required-aria-props -- aria-controls/expanded 由 reka Popover 在运行期接线 -->
              <Button
                variant="outline"
                role="combobox"
                :aria-label="t('provider.driverFilter')"
                :disabled="!driversHandle.loadedOnce.value"
                class="w-full justify-between font-normal sm:w-56"
                data-testid="provider-driver-filter"
              >
                <span class="flex min-w-0 items-center gap-2">
                  <DriverIcon v-if="driverFilter !== 'all'" :icon-key="driverOf(driverFilter)?.icon_key ?? null" :label="driverFilterLabel" size="size-4" />
                  <span class="truncate">{{ driverFilterLabel }}</span>
                </span>
                <MorphIcon :icon="ChevronsUpDown" reducedMotion="user" class="size-4 shrink-0 opacity-50" />
              </Button>
            </PopoverTrigger>
            <PopoverContent class="w-(--reka-popover-trigger-width) p-0" align="start">
              <Command>
                <CommandInput :placeholder="t('provider.driverSearch')" :aria-label="t('provider.driverFilter')" />
                <CommandList>
                  <CommandEmpty>{{ t('provider.driverFilterEmpty') }}</CommandEmpty>
                  <CommandGroup>
                    <CommandItem value="all" class="gap-2" @select="() => pickDriver('all')">
                      <MorphIcon :icon="Check" reducedMotion="user" class="size-4" :class="driverFilter === 'all' ? 'opacity-100' : 'opacity-0'" />
                      {{ t('provider.allDrivers') }}
                    </CommandItem>
                    <CommandItem
                      v-for="d in drivers"
                      :key="d.name"
                      :value="`${d.name} ${driverName(d) || d.name}`"
                      class="gap-2"
                      @select="() => pickDriver(d.name)"
                    >
                      <MorphIcon :icon="Check" reducedMotion="user" class="size-4" :class="driverFilter === d.name ? 'opacity-100' : 'opacity-0'" />
                      <DriverIcon :icon-key="d.icon_key ?? null" :label="driverName(d) || d.name" size="size-4" />
                      <span class="truncate">{{ driverName(d) || d.name }}</span>
                    </CommandItem>
                  </CommandGroup>
                </CommandList>
              </Command>
            </PopoverContent>
          </Popover>
          <template #actions>
            <!-- 新建入口归「提供商」板块(实例 Tab)内,凭证 Tab 不显示。 -->
            <Button data-testid="provider-create" @click="router.push('/console/providers/new')">
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('provider.create') }}
            </Button>
          </template>
        </FilterBar>
        <BatchToolbar
          v-if="rows.length > 0"
          :count="batch.count.value"
          :busy="batchBusy"
          @action="runBatch"
          @clear="batch.clear()"
        />
        <div class="relative">
          <!-- DUBNIUM_V1 D5(令⑤):表格列表(全站唯一表格宿主);窄容器键值卡自动降级。 -->
          <StackTable :caption="t('provider.title')">
            <template #mobile>
              <MobileCardList :rows="rows">
                <MobileCard
                  v-for="row in rows"
                  :key="row.id"
                  :title="row.display_name"
                  :testid="`provider-mobile-${row.id}`"
                  :selected="batch.isSelected(row.id)"
                  :class="row.id === createdId ? 'ring-2 ring-primary' : ''"
                >
                  <template #leading>
                    <Checkbox
                      :model-value="batch.isSelected(row.id)"
                      :aria-label="row.display_name"
                      class="mt-0.5"
                      @update:model-value="() => batch.toggle(row.id)"
                    />
                    <DriverIcon :icon-key="driverOf(row.driver_name)?.icon_key ?? null" :label="row.display_name" size="size-4" class="mt-0.5 shrink-0" />
                  </template>
                  <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                    <MobileCardField :label="t('provider.driver')">
                      {{ driverName(driverOf(row.driver_name)) || row.driver_name }}
                    </MobileCardField>
                    <MobileCardField :label="t('provider.protocols')" span="full">
                      <span class="flex min-w-0 flex-wrap gap-1">
                        <Badge v-for="pr in row.protocols" :key="pr" variant="outline" class="text-2xs">{{ protocolLabel(pr) }}</Badge>
                      </span>
                    </MobileCardField>
                    <MobileCardField :label="t('provider.columnModels')">
                      <span class="tabular-nums">{{ row.model_count ?? 0 }}</span>
                    </MobileCardField>
                    <MobileCardField :label="t('provider.columnCredentials')">
                      <span class="tabular-nums">{{ row.credential_count ?? 0 }}</span>
                    </MobileCardField>
                    <MobileCardField :label="t('provider.visibility')">
                      <VisibilityCell
                        :public="row.is_public ?? true"
                        :disabled="visibilityBusy === row.id"
                        :label="row.display_name"
                        @update:public="(v: boolean) => toggleVisibility(row, v)"
                      />
                    </MobileCardField>
                  </div>
                  <template #actions>
                    <StatusSwitchCell
                      :active="row.is_active"
                      :disabled="activeBusy === row.id"
                      :label="row.display_name"
                      :testid="`provider-active-${row.id}`"
                      @update:active="(v: boolean) => toggleActive(row, v)"
                    />
                    <RowActions :items="actionsOf(row)" :test-id="`provider-more-${row.id}`" />
                  </template>
                </MobileCard>
              </MobileCardList>
            </template>
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.check.cls" data-col-display="control">
                  <Checkbox
                    :model-value="batch.allSelected.value"
                    :indeterminate="batch.someSelected.value"
                    :aria-label="t('batch.selectAll')"
                    @update:model-value="() => batch.toggleAll()"
                  />
                </TableHead>
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('provider.providerFilter') }}</TableHead>
                <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('provider.driver') }}</TableHead>
                <TableHead :class="COL.badge.cls" data-col-display="metric" data-col-priority="secondary">{{ t('provider.protocols') }}</TableHead>
                <TableHead :class="COL.num.cls" data-col-display="metric" data-col-priority="secondary">{{ t('provider.columnModels') }}</TableHead>
                <TableHead :class="COL.num.cls" data-col-display="metric" data-col-priority="secondary">{{ t('provider.columnCredentials') }}</TableHead>
                <TableHead :class="COL.visibility.cls" data-col-display="control" data-col-kind="state">{{ t('provider.visibility') }}</TableHead>
                <TableHead :class="COL.state.cls" data-col-display="control" data-col-kind="state">{{ t('provider.status') }}</TableHead>
                <TableHead :class="COL.action.cls" data-col-display="action" />
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow
                v-for="row in rows"
                :key="row.id"
                v-memo="[row, activeBusy === row.id, visibilityBusy === row.id, row.id === createdId, batch.selected.value.has(row.id)]"
                data-testid="provider-row"
                :class="row.id === createdId ? 'ring-2 ring-primary' : ''"
              >
                <TableCell :class="COL.check.cls">
                  <Checkbox
                    :model-value="batch.isSelected(row.id)"
                    :aria-label="row.display_name"
                    @update:model-value="() => batch.toggle(row.id)"
                  />
                </TableCell>
                <TableCell :class="COL.name.cls + ' font-medium'">
                  <span class="flex min-w-0 items-center gap-2">
                    <DriverIcon
                      :icon-key="driverOf(row.driver_name)?.icon_key ?? null"
                      :label="row.display_name"
                      size="size-4"
                    />
                    <span class="min-w-0 truncate">{{ row.display_name }}</span>
                  </span>
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <span class="text-xs text-muted-foreground">{{ driverName(driverOf(row.driver_name)) || row.driver_name }}</span>
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <span class="flex min-w-0 flex-wrap gap-1">
                    <Badge v-for="p in row.protocols" :key="p" variant="outline" class="text-2xs">{{ protocolLabel(p) }}</Badge>
                  </span>
                </TableCell>
                <TableCell :class="COL.num.cls + ' tabular-nums'">{{ row.model_count ?? 0 }}</TableCell>
                <TableCell :class="COL.num.cls + ' tabular-nums'">{{ row.credential_count ?? 0 }}</TableCell>
                <TableCell :class="COL.visibility.cls">
                  <!-- WO-166 令②:与凭证管理面同构 —— 可见性 = 行内 Select,状态 = 行内 Switch。 -->
                  <VisibilityCell
                    :public="row.is_public ?? true"
                    :disabled="visibilityBusy === row.id"
                    :label="row.display_name"
                    @update:public="(v: boolean) => toggleVisibility(row, v)"
                  />
                </TableCell>
                <TableCell :class="COL.state.cls">
                  <StatusSwitchCell
                    :active="row.is_active"
                    :disabled="activeBusy === row.id"
                    :label="row.display_name"
                    :testid="`provider-active-${row.id}`"
                    @update:active="(v: boolean) => toggleActive(row, v)"
                  />
                </TableCell>
                <TableCell :class="COL.action.cls">
                  <RowActions
                    :items="actionsOf(row)"
                    :test-id="`provider-more-${row.id}`"
                  />
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <LoadingOverlay :active="listHandle.loadedOnce.value && listHandle.loading.value" />
        </div>
        <!-- AMERICIUM D5(令⑤):分页器 = 列表控件(Card 内,随表格同容器) -->
        <PagerBar
          :page="page"
          :page-size="pageSize"
          :total="total"
          @update:page="(p: number) => { page = p; listHandle.run() }"
          @update:page-size="(s: number) => { pageSize = s; page = 1; listHandle.run() }"
        />
      </CardContent>
    </Card>

    <Card v-if="listHandle.error.value">
      <CardContent class="py-8 text-center text-sm text-muted-foreground">
        {{ t('common.loadingError') }}
      </CardContent>
    </Card>
      </TabsContent>
      <TabsContent value="credentials">
        <ProviderCredentialsPanel />
      </TabsContent>
    </Tabs>
  </div>
</template>
