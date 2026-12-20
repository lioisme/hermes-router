<script setup lang="ts">
/**
 * RADIUM_V1 D8：用户凭证（第八十七次业主令⑥）→ FERMIUM_V1 令⑦⑧改判。
 *
 * 用户域**唯一**凭证管理界面：选择提供商 → 添加/启停/删除/详情 + **批量管理**
 * （FERMIUM_V1 D6 令⑦:多选 + 批量启停/删除,set-based 单事务）。
 * 提交 = **类型感知**（FERMIUM_V1 D7 令⑧:驱动 `credential_acquisition` 声明
 * 单源 —— 手贴 Key/Token/账密逐类型表单;铸造类走授权流,授权码/设备码/扫码
 * （QrCode 单源出码）/短信（手机号 + 轮询完成）,不伪造粘贴入口）。
 */
import { Eye, KeyRound, Plus, SquarePen, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { EntityHealthDto, ProviderCredential, ProviderInstanceUserView } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { t } from '@/locales'
import { providerName } from '@/lib/domain/driverLabels'
import { COL } from '@/lib/columns'
import { BatchToolbar, FilterBar, FilterSelect, MobileCard, MobileCardField, MobileCardList, SearchInput, DriverIcon, HealthBadge, PageHeader, PagerBar, RowActions, StackTable, StatusSwitchCell, TablePanelSkeleton, TruncatedText, VisibilityCell } from '@/lib/components'
import { EMPTY_VALUE, formatEpochSeconds } from '@/lib/format'
import { credentialAcquisitionLabel } from '@/lib/domain/credentialAcquisition'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Field, FieldLabel } from '@/components/ui/field'
import { useUiStore } from '@/stores/ui'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

const router = useRouter()
const instancesHandle = useAsyncData(() => providerInstancesApi.userInstances(), {
  queryKey: ['radium-user-providers'],
})
const instances = computed<ProviderInstanceUserView[]>(() => instancesHandle.data.value ?? [])
/** DUBNIUM_V1 D4:凭证行 → 所属实例(专业 ID 匹配;icon_key 呈现)。 */
function instanceOf(id: string): ProviderInstanceUserView | undefined {
  return instances.value.find(i => i.id === id)
}

const filterInstance = ref('')
const instanceFilterOptions = computed(() => [
  { value: 'all', label: t('provider.allProviders') },
  ...instances.value.map(i => ({ value: String(i.id), label: providerName(i) })),
])
const credQuery = ref('')
// WO-123 令⑨:服务端分页(实例筛选随查询下发,筛选变更回页 1;5s 轮询 = 重取当前视图)。
const ui = useUiStore()
const credPage = ref(1)
const credPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; credPage.value = 1 } })
const credTotal = computed(() => credentialsHandle.data.value?.total ?? 0)
const credentialsHandle = useAsyncData(
  () => providerInstancesApi.myCredentialsPaged(
    credPage.value,
    credPageSize.value,
    filterInstance.value === '' ? undefined : filterInstance.value,
    credQuery.value.trim() === '' ? undefined : credQuery.value.trim(),
  ),
  { queryKey: ['radium-user-credentials'], arrayKey: 'provider_credentials', refetchInterval: 30_000 },
)
watch(filterInstance, () => { credPage.value = 1 })
watch(credQuery, () => { credPage.value = 1 })
const credentials = computed(() => credentialsHandle.data.value?.provider_credentials ?? [])

// ---- FERMIUM_V1 D6(令⑦):批量管理(可见集 = 过滤后行;批量成功后清空 + 重取) ----
type BatchOp = 'enable' | 'disable' | 'delete'
const batch = useBatchSelection(() => credentials.value.map(c => c.id))
const batchBusy = ref(false)

async function runBatch(op: BatchOp) {
  // DUBNIUM_V1 D4:选择集即专业 ID(批量载荷 uid 闭集,零 Number 化)。
  const ids = [...batch.selected.value as Set<string>]
  if (ids.length === 0) return
  const ok = await useConfirm().ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r = await providerInstancesApi.batchMyCredentials({ action: op, ids })
    if (op === 'delete') {
      notifySuccess('provider.credentialBatchDeleted', { deleted: r.deleted ?? 0 })
    }
    else {
      notifySuccess('provider.credentialBatchToggled', { updated: r.updated ?? 0 })
    }
    batch.clear()
    await credentialsHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

/** 添加凭证 = 独立创建页(2026-12-15 令⑤);带上当前筛选实例作为预选。 */
const createTo = computed(() => filterInstance.value === ''
  ? '/credentials/new'
  : `/credentials/new?instance=${encodeURIComponent(filterInstance.value)}`)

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

function healthDetail(h?: EntityHealthDto): string {
  if (!h) return ''
  const reason = h.reason ? ` · ${h.reason}` : ''
  if (h.state === 'cooling' || h.state === 'open') {
    const until = h.cooldown_until ? formatEpochSeconds(h.cooldown_until) : EMPTY_VALUE
    return `${t('health.until', { time: until })}${reason}`
  }
  return h.state === 'retired' ? `${t('health.retired')}${reason}` : ''
}

async function toggle(row: ProviderCredential, active: boolean) {
  try {
    await providerInstancesApi.updateCredential(row.id, { is_active: active })
    await credentialsHandle.applySnapshot<ProviderCredential>(
      c => c.id === row.id,
      c => ({ ...c, is_active: active }),
    )
  }
  catch (e) {
    notifyError(e)
  }
}

/** UNQUADPENTIUM_V1 令③:可见性切换(private = 仅本人可被撮合 / public = 平台开放)。 */
async function changeVisibility(row: ProviderCredential, visibility: 'private' | 'public') {
  if ((row.visibility ?? 'public') === visibility) return
  try {
    await providerInstancesApi.updateCredential(row.id, { visibility })
    await credentialsHandle.applySnapshot<ProviderCredential>(
      c => c.id === row.id,
      c => ({ ...c, visibility }),
    )
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

async function remove(row: ProviderCredential) {
  const ok = await useConfirm().ask({
    title: t('provider.deleteCredentialTitle'),
    body: t('provider.deleteCredentialBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await providerInstancesApi.removeCredential(row.id)
    notifySuccess('common.deleteSuccess')
    await credentialsHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
}

// SEABORGIUM_V1 D9(令⑨):凭证「备注」支持重命名(行操作 + 重命名对话框;
// 后端 PATCH updateCredential{ label } 已就绪,零后端改动)。
const renameOpen = ref(false)
const renameTarget = ref<ProviderCredential | null>(null)
const renameLabel = ref('')
function openRename(row: ProviderCredential) {
  renameTarget.value = row
  renameLabel.value = row.label ?? ''
  renameOpen.value = true
}
async function submitRename() {
  const row = renameTarget.value
  if (!row) return
  const next = renameLabel.value.trim()
  try {
    await providerInstancesApi.updateCredential(row.id, { label: next })
    notifySuccess('common.updateSuccess')
    await credentialsHandle.applySnapshot<ProviderCredential>(
      c => c.id === row.id,
      c => ({ ...c, label: next }),
    )
    renameOpen.value = false
    renameTarget.value = null
  }
  catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('provider.myCredentials')" :subtitle="t('provider.myCredentialsSubtitle')" />

    <Card>
      <CardContent class="flex flex-col gap-4">
        <!-- 板块内工具栏:筛选只服务本凭证表,不放到页面级。 -->
        <FilterBar>
          <FilterSelect
            searchable
            :model-value="filterInstance === '' ? 'all' : filterInstance"
            :options="instanceFilterOptions"
            :label="t('provider.providerFilter')"
            testid="credential-provider-filter"
            @update:model-value="(v) => { filterInstance = v === 'all' ? '' : v }"
          >
            <template #icon="{ option }">
              <DriverIcon
                v-if="option && option.value !== 'all'"
                :icon-key="instanceOf(option.value)?.icon_key ?? null"
                :label="providerName(instanceOf(option.value))"
                size="size-4"
              />
            </template>
          </FilterSelect>
          <SearchInput v-model="credQuery" :placeholder="t('provider.credentialSearch')" testid="credential-search" />
          <template #actions>
            <Button v-if="instances.length > 0" as-child data-testid="credential-add">
              <RouterLink :to="createTo">
                <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                {{ t('provider.addCredential') }}
              </RouterLink>
            </Button>
            <Button v-else disabled data-testid="credential-add">
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('provider.addCredential') }}
            </Button>
          </template>
        </FilterBar>
        <!-- FERMIUM_V1 D6(令⑦):批量工具条(ready 态常驻;动作 = 启停/删除) -->
        <BatchToolbar
          v-if="credentialsHandle.phase.value === 'ready' && credentials.length > 0"
          :count="batch.count.value"
          :busy="batchBusy"
          @action="runBatch"
          @clear="batch.clear()"
        />
        <TablePanelSkeleton
          v-if="credentialsHandle.phase.value === 'loading'"
          bare
          :gap="4"
          :rows="credPageSize"
          :toolbar="false"
        />
        <Empty v-else-if="credentialsHandle.error.value" class="py-10" data-testid="credentials-error">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button variant="ghost" size="sm" @click="credentialsHandle.run">
              {{ t('common.retry') }}
            </Button>
          </EmptyContent>
        </Empty>
        <Empty v-else-if="credentials.length === 0" class="py-10">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="KeyRound" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('provider.myCredentialsEmpty') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button v-if="instances.length > 0" size="sm" as-child>
              <RouterLink :to="createTo">{{ t('provider.addCredential') }}</RouterLink>
            </Button>
          </EmptyContent>
        </Empty>
        <StackTable v-else :caption="t('provider.myCredentials')">
          <template #mobile>
            <MobileCardList :rows="credentials" :empty-title="t('provider.myCredentialsEmpty')">
              <MobileCard
                v-for="row in credentials"
                :key="row.id"
                :testid="`credential-mobile-${row.id}`"
                :selected="batch.selected.value.has(row.id)"
              >
                <template #leading>
                  <Checkbox
                    :model-value="batch.selected.value.has(row.id)"
                    :aria-label="row.label"
                    class="mt-0.5"
                    @update:model-value="() => batch.toggle(row.id)"
                  />
                </template>
                <template #title>
                  <RouterLink :to="`/credentials/${row.id}`" class="flex min-w-0 items-center gap-2 hover:underline">
                    <DriverIcon :icon-key="instanceOf(row.instance_id)?.icon_key ?? null" :label="row.instance_display_name" size="size-4" />
                    <span class="min-w-0 font-medium break-words">{{ row.instance_display_name }}</span>
                  </RouterLink>
                </template>
                <template #badge>
                  <HealthBadge
                    :state="row.health?.state ?? 'active'"
                    :label="healthLabel(row.health)"
                    :detail="healthDetail(row.health)"
                  />
                </template>
                <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                  <MobileCardField :label="t('provider.value')" span="full" mono>
                    {{ row.key_hint || EMPTY_VALUE }}
                    <Badge
                      v-if="row.auth_method === 'account_password'"
                      variant="outline"
                      class="ml-1 text-xs"
                      :data-testid="`credential-rebuild-${row.id}`"
                    >{{ t('provider.credentialRebuildLabel') }}</Badge>
                  </MobileCardField>
                  <MobileCardField :label="t('provider.credentialType')">
                    {{ credentialAcquisitionLabel(row.auth_method) }}
                  </MobileCardField>
                  <MobileCardField :label="t('provider.label')">
                    {{ row.label || EMPTY_VALUE }}
                  </MobileCardField>
                  <MobileCardField :label="t('provider.validatedAt')">
                    {{ row.validated_at ? formatEpochSeconds(row.validated_at) : '—' }}
                  </MobileCardField>
                  <MobileCardField :label="t('provider.visibility')">
                    <VisibilityCell
                      :public="(row.visibility ?? 'public') === 'public'"
                      :label="row.label"
                      @update:public="(v: boolean) => changeVisibility(row, v ? 'public' : 'private')"
                    />
                  </MobileCardField>
                </div>
                <template #actions>
                  <StatusSwitchCell
                    :active="row.is_active"
                    :label="row.label"
                    @update:active="(v: boolean) => toggle(row, v)"
                  />
                  <RowActions :items="[
                    { key: 'detail', label: t('provider.detail'), icon: Eye, onSelect: () => router.push(`/credentials/${row.id}`) },
                    { key: 'rename', label: t('common.rename'), icon: SquarePen, onSelect: () => openRename(row) },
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
              <!-- LAWRENCIUM_V1 D2(令②):七列契约 — 提供商 → 凭证类型 → Value
                   → 备注 → 校验时间 → 状态 → 更多(勾选列为批量控制,非数据列)
                   (UNTRIENNIUM_V1 令④:「认证方式」词面改判「凭证类型」) -->
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('provider.providerFilter') }}</TableHead>
              <TableHead :class="COL.text.cls" data-col-display="metric">{{ t('provider.credentialType') }}</TableHead>
              <TableHead :class="COL.text.cls" data-col-display="mono" data-col-priority="secondary">{{ t('provider.value') }}</TableHead>
              <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">{{ t('provider.label') }}</TableHead>
              <TableHead :class="COL.datetime.cls" data-col-display="multi" data-col-priority="secondary">{{ t('provider.validatedAt') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('health.title') }}</TableHead>
              <TableHead :class="COL.visibility.cls" data-col-display="control" data-col-kind="state">{{ t('provider.visibility') }}</TableHead>
              <TableHead :class="COL.state.cls" data-col-display="control" data-col-kind="state">{{ t('provider.status') }}</TableHead>
              <TableHead :class="COL.action.cls" />
            </TableRow>
          </TableHeader>
          <TableBody>
            <!-- NEXUS_V2 D7 同律(FERMIUM_V1 D6):行级 v-memo,勾选切换只重渲受影响行 -->
            <TableRow
              v-for="row in credentials"
              :key="row.id"
              v-memo="[row, batch.selected.value.has(row.id), credentialsHandle.error.value]"
            >
              <TableCell :class="COL.check.cls">
                <Checkbox
                  :model-value="batch.selected.value.has(row.id)"
                  :aria-label="row.label"
                  @update:model-value="() => batch.toggle(row.id)"
                />
              </TableCell>
              <TableCell :class="COL.name.cls + ' font-medium'">
                <RouterLink :to="`/credentials/${row.id}`" class="flex w-full min-w-0 items-center gap-2 hover:underline">
                  <!-- DUBNIUM_V1 D2(令②):提供商列 = 图标+名称,编号不上面(专业 ID
                       承担身份,前端零编号;`credential-instance-id` 退役) -->
                  <DriverIcon
                    :icon-key="instanceOf(row.instance_id)?.icon_key ?? null"
                    :label="row.instance_display_name"
                    size="size-4"
                  />
                  <TruncatedText class="min-w-0 flex-1" :text="row.instance_display_name" />
                </RouterLink>
              </TableCell>
              <TableCell :class="COL.text.cls">
                <!-- DUBNIUM_V1 D2(令②):认证方式列纯文字,去图标 -->
                <div class="flex min-w-0 items-center gap-1">
                  <TruncatedText class="min-w-0 flex-1 text-xs" :text="credentialAcquisitionLabel(row.auth_method)" />
                  <!-- COPERNICIUM S02(G1-T3,令⑱/Q-7):账密轨收口后存量行 fail-closed
                       提示重建(提交面 manifest 闸已自动拒绝该型新凭证与再验证) -->
                  <Badge
                    v-if="row.auth_method === 'account_password'"
                    variant="outline"
                    class="shrink-0 text-xs"
                    :data-testid="`credential-rebuild-${row.id}`"
                  >{{ t('provider.credentialRebuildLabel') }}</Badge>
                </div>
              </TableCell>
              <TableCell :class="COL.text.cls + ' font-mono text-xs'">
                <!-- DUBNIUM_V1 D2(令②):Value 列不标注认证方式(徽标退役),只留脱敏值 -->
                <TruncatedText :text="row.key_hint || EMPTY_VALUE" />
              </TableCell>
              <TableCell :class="COL.text.cls">
                <TruncatedText class="text-sm" :text="row.label" />
              </TableCell>
              <TableCell :class="COL.datetime.cls + ' text-xs'" data-col-display="multi">
                {{ row.validated_at ? formatEpochSeconds(row.validated_at) : '—' }}
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <HealthBadge
                  :state="row.health?.state ?? 'active'"
                  :label="healthLabel(row.health)"
                  :detail="healthDetail(row.health)"
                />
              </TableCell>
              <TableCell :class="COL.visibility.cls">
                <!-- UNQUADPENTIUM_V1 令③:可见性行内切换(私有 = 仅本人;公开 = 平台开放) -->
                <VisibilityCell
                  :public="(row.visibility ?? 'public') === 'public'"
                  :label="row.label"
                  @update:public="(v: boolean) => changeVisibility(row, v ? 'public' : 'private')"
                />
              </TableCell>
              <TableCell :class="COL.state.cls">
                <!-- UNBIQUADIUM D3(WO-122 令⑥):状态列只留开关 -->
                <StatusSwitchCell
                  :active="row.is_active"
                  :label="row.label"
                  @update:active="(v: boolean) => toggle(row, v)"
                />
              </TableCell>
              <TableCell :class="COL.action.cls">
                <RowActions :items="[
                  { key: 'detail', label: t('provider.detail'), icon: Eye, onSelect: () => router.push(`/credentials/${row.id}`) },
                  { key: 'rename', label: t('common.rename'), icon: SquarePen, onSelect: () => openRename(row) },
                  { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => remove(row) },
                ]"
/>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <!-- WO-123 令⑨:分页器(服务端 page/page_size 单源);WO-127 批2 令③:
             v-model 写回页码载荷(旧式箭头吞载荷 ⇒ 页码恒 1),箭头改方法引用只作重取 -->
        <PagerBar
          v-model:page="credPage"
          v-model:page-size="credPageSize"
          class="mt-4"
          :total="credTotal"
          @update:page="credentialsHandle.run"
          @update:page-size="credentialsHandle.run"
        />
      </CardContent>
    </Card>

    <!-- SEABORGIUM_V1 D9(令⑨):凭证备注重命名对话框(后端 PATCH updateCredential{ label }) -->
    <Dialog :open="renameOpen" @update:open="(v: boolean) => (renameOpen = v)">
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{{ t('common.rename') }}</DialogTitle>
        </DialogHeader>
        <form @submit.prevent="submitRename">
          <Field>
            <FieldLabel for="cred-rename-label">{{ t('provider.label') }}</FieldLabel>
            <Input
              id="cred-rename-label"
              v-model="renameLabel"
              maxlength="128"
              data-testid="credential-rename-input"
            />
          </Field>
          <DialogFooter class="mt-6">
            <Button
              type="button"
              variant="outline"
              @click="renameOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              data-testid="credential-rename-submit"
            >
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
