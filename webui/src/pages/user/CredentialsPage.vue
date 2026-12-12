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
import type { AcceptableValue } from '@/components/ui/select'
import { Eye, KeyRound, Plus, SquarePen, Trash2 } from 'lucide'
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
import { DIALOG_WIDTH } from '@/lib/dialog'
import { newIdempotencyKey } from '@/lib/idempotency'
import { BatchToolbar, DriverConfigForm, FilterBar, MobileCard, MobileCardField, MobileCardList, SearchInput, DriverIcon, DriverWebsiteLink, HealthBadge, PageHeader, PagerBar, PasswordInput, RowActions, StackTable, StatusSwitchCell, TablePanelSkeleton, TruncatedText, UpstreamOAuthFlowPanel, VisibilityCell } from '@/lib/components'
import { EMPTY_VALUE, formatEpochSeconds } from '@/lib/format'
import { credentialAcquisitionLabel, credentialAcquisitionVisual } from '@/lib/domain/credentialAcquisition'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { useUiStore } from '@/stores/ui'
import { Textarea } from '@/components/ui/textarea'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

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
  { queryKey: ['radium-user-credentials'], arrayKey: 'provider_credentials', refetchInterval: 5000 },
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

const dialogOpen = ref(false)
const submitting = ref(false)
const form = ref({ instance_id: '', label: '', api_key: '', visibility: 'public' as 'public' | 'private' })
const selectedInstance = computed(() => instances.value.find(i => i.id === form.value.instance_id))
// WO-123 令④:非开放实例对用户完全不可见(后端列表已滤),置灰分支退役。
const oauthProviders = computed(() => selectedInstance.value?.oauth ?? null)

// ---- FERMIUM_V1 D7(令⑧):类型感知提交 —— 手贴类逐类型表单(声明单源 =
//      `credential_acquisition.paste`;api_key/token/cookie 单输入)。
//      COPERNICIUM S02(G1-T3,令⑱):account_password 账密双格退役 —— custom
//      驱动收口 api_key 单值,九类闭集与词面映射保留(展示闭集,非声明面);
//      多 paste 类型选择器机制保留(数据驱动泛化,现无驱动命中,F-10 登记
//      G14 复核)。 ----
const pasteKinds = computed(() =>
  (selectedInstance.value?.credential_acquisition_detail ?? []).filter(a => a.paste).map(a => a.kind),
)
const selectedPasteKind = ref('')

watch(() => form.value.instance_id, () => {
  selectedPasteKind.value = pasteKinds.value[0] ?? ''
})

const flows = computed<string[]>(() => oauthProviders.value?.flows ?? [])

// TENNESSINE D1:授权块/手贴块改独立 v-if(共存)后,守卫语义(整停/停收 ⇒ 表单
// 面收起)收敛为单一谓词 —— 与旧排他链的 else-if 截断同律,零第二实现。
const formUsable = computed(() =>
  !!selectedInstance.value && selectedInstance.value.is_active !== false)

// LANTHANUM D11(TG01 矩阵 captcha_gated 位):人机验证呈现 —— 该提供商授权前
// 须在**原站**完成人机验证(本站零求解,设备码+验证码闸驱动先例);显示条件 = 凭证获取声明
// `credential_acquisition[].kind === 'captcha_gated'`(声明单源,禁驱动 id 特判)。
const captchaGated = computed(() =>
  (selectedInstance.value?.credential_acquisition_detail ?? []).some(a => a.kind === 'captcha_gated'))

// PROTACTINIUM_V1 D1(令①):凭证字段 = 驱动 `credential_schema` 声明(如 cloudflare
// `account_id`)—— 与主密钥同随凭证行走,按用户隔离;渲染复用 DriverConfigForm
// (声明式,零第二实现),答案经 `fields` 随提交收敛到凭证行。声明随用户面实例
// DTO 下发(`/api/v1/provider-instances` 内联 credential_schema + driver_i18n,
// 零 admin 端点依赖)。
const credentialFields = computed(() => selectedInstance.value?.credential_schema ?? [])
const fields = ref<Record<string, unknown>>({})

function openCreate() {
  // WO-123 令④:列表内全是开放实例(后端已滤),无需再筛。
  const first = filterInstance.value === ''
    ? instances.value[0]
    : instances.value.find(i => i.id === filterInstance.value)
  form.value = { instance_id: first?.id ?? '', label: '', api_key: '', visibility: 'public' }
  selectedPasteKind.value =
    (instances.value.find(i => i.id === (first?.id ?? ''))?.credential_acquisition_detail ?? [])
      .filter(a => a.paste)[0]?.kind ?? ''
  fields.value = {}
  dialogOpen.value = true
}

async function submitPaste() {
  const kind = selectedPasteKind.value
  if (!form.value.instance_id || !kind) return
  // MENDELEVIUM_V1 D3(令④):cookie 是秘密材料 —— 空白/换行按原样保存(禁 trim)
  const isCookie = kind === 'cookie'
  if (isCookie ? form.value.api_key.length === 0 : !form.value.api_key.trim()) return
  submitting.value = true
  try {
    await providerInstancesApi.submitCredential(
      form.value.instance_id,
      {
        label: form.value.label.trim() || undefined,
        api_key: isCookie ? form.value.api_key : form.value.api_key.trim(),
        // FERMIUM_V1 D7:auth_method 显式随声明(COPERNICIUM S02 令⑱:
        // account_key 账密轨退役,custom 收口 api_key 单值)
        auth_method: kind,
        fields: Object.keys(fields.value).length > 0 ? fields.value : undefined,
        // UNHEXHEXIUM_V1 W5:首次提交即落可见性(默认 public)。
        visibility: form.value.visibility,
      },
      newIdempotencyKey(),
    )
    dialogOpen.value = false
    notifySuccess('common.createSuccess')
    await credentialsHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    submitting.value = false
  }
}

/** TENNESSINE D1:授权铸造成功(共享面板 emitted)⇒ 关对话框 + 重取列表;
 *  流态复位/成功通知由 UpstreamOAuthFlowPanel 内聚(SEABORGIUM 三态/LANTHANUM
 *  粘贴通道随组件整体搬迁,行为零改)。 */
async function onOAuthCreated() {
  dialogOpen.value = false
  await credentialsHandle.run()
}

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
      <CardHeader>
        <CardTitle>{{ t('provider.myCredentials') }}<CardDescription>{{ t('provider.myCredentialsSubtitle') }}</CardDescription></CardTitle>
      </CardHeader>
      <CardContent class="flex flex-col gap-4">
        <!-- 板块内工具栏:筛选只服务本凭证表,不放到页面级。 -->
        <FilterBar>
          <Select
            :model-value="filterInstance === '' ? 'all' : String(filterInstance)"
            @update:model-value="(v: AcceptableValue) => (filterInstance = v === 'all' ? '' : String(v))"
          >
            <SelectTrigger class="w-full sm:w-56 text-xs" :aria-label="t('provider.providerFilter')">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all" class="text-xs">{{ t('provider.allProviders') }}</SelectItem>
              <!-- WO-111 G9-T2(令㉑):筛选 = 读面,不受「接受提交」开关越界禁用(正交律
                   —— 停收实例的存量凭证仍可筛选查看);整停实例挂停用徽标如实呈现。 -->
              <SelectItem
                v-for="i in instances"
                :key="i.id"
                :value="String(i.id)"
                class="text-xs"
              >
                <!-- WO-118 令③:实例筛选下拉对齐创建对话框(实例 = 驱动图标) -->
                <span class="inline-flex items-center gap-2">
                  <DriverIcon
                    :icon-key="i.icon_key ?? null"
                    :label="providerName(i)"
                    size="size-4"
                  />
                  {{ providerName(i) }}
                  <Badge
                    v-if="i.is_active === false"
                    variant="secondary"
                    class="text-muted-foreground"
                  >
                    {{ t('status.inactive') }}
                  </Badge>
                </span>
              </SelectItem>
            </SelectContent>
          </Select>
                  <SearchInput v-model="credQuery" :placeholder="t('provider.driverSearch')" testid="credential-search" />
          <template #actions>
            <Button :disabled="instances.length === 0" data-testid="credential-add" @click="openCreate">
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
        <Empty v-else-if="credentials.length === 0" class="py-10">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="KeyRound" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('provider.myCredentialsEmpty') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button size="sm" :disabled="instances.length === 0" @click="openCreate">
              {{ t('provider.addCredential') }}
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
                    {{ row.validated_at ? formatEpochSeconds(row.validated_at) : t('provider.notValidated') }}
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
                {{ row.validated_at ? formatEpochSeconds(row.validated_at) : t('provider.notValidated') }}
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

    <Dialog :open="dialogOpen" @update:open="(v: boolean) => (dialogOpen = v)">
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>{{ t('provider.addCredential') }}</DialogTitle>
        </DialogHeader>
        <form @submit.prevent="submitPaste">
          <FieldGroup>
            <Field>
              <FieldLabel for="pc-provider">{{ t('provider.providerFilter') }}</FieldLabel>
              <Select
                :model-value="String(form.instance_id)"
                @update:model-value="(v: unknown) => { form.instance_id = String(v); fields = {} }"
              >
                <SelectTrigger id="pc-provider" class="w-full">
                  <SelectValue :placeholder="t('provider.selectProvider')" />
                </SelectTrigger>
                <SelectContent>
                  <!-- WO-123 令④:非开放实例不出现在数据中(后端已滤);
                       整停挂停用徽标如实呈现。 -->
                  <SelectItem
                    v-for="i in instances"
                    :key="i.id"
                    :value="String(i.id)"
                  >
                    <span class="inline-flex items-center gap-2">
                      <DriverIcon
                        :icon-key="i.icon_key ?? null"
                        :label="providerName(i)"
                        size="size-4"
                      />
                      {{ providerName(i) }}
                      <Badge
                        v-if="i.is_active === false"
                        variant="secondary"
                        class="text-muted-foreground"
                      >
                        {{ t('status.inactive') }}
                      </Badge>
                    </span>
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="pc-label">{{ t('provider.label') }}</FieldLabel>
              <!-- S06(G7-T3,令⑨):留空由后端以身份材料自动备注(显式输入恒优先) -->
              <Input id="pc-label" v-model="form.label" maxlength="128" :placeholder="t('provider.labelPlaceholder')" />
              <!-- THORIUM D8(令⑧):词面「备注」+ 自由说明语义(标签退役) -->
            </Field>
            <Field>
              <!-- UNHEXHEXIUM_V1 W5:可见性可在首次提交时选择(默认 public)。 -->
              <FieldLabel for="pc-visibility">{{ t('provider.visibility') }}</FieldLabel>
              <Select v-model="form.visibility">
                <SelectTrigger id="pc-visibility" :aria-label="t('provider.visibility')">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="public">{{ t('provider.visibilityPublic') }}</SelectItem>
                  <SelectItem value="private">{{ t('provider.visibilityPrivate') }}</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <!-- WO-111 G9-T2(令㉑):整停实例 = 不可服务,如实呈现停用提示(不渲染
                 提交表单 —— 与后端提交面 is_active 闸 404 同口径,零死端交互)。 -->
            <template v-if="selectedInstance && selectedInstance.is_active === false">
              <p
                class="text-sm text-muted-foreground"
                data-testid="credential-instance-stopped"
              >
              </p>
            </template>
            <!-- TENNESSINE D1(令①):授权主位 —— 铸造流面板 = 共享单源
                 UpstreamOAuthFlowPanel(用户/管理面同构)。病根修复:旧排他链
                 `v-else-if="pasteKinds.length > 0"` 在前,令声明了任一手贴类型的
                 驱动的 OAuth 分支结构性不可达;本块改独立 v-if 与手贴兜底**共存**
                 (分流 = 声明单源,禁驱动 id 特判,FND-5)。 -->
            <!-- UNBIQUADIUM D5(WO-122 令④):一键跳官网创建凭证(词面 = 令⑰「前往获取凭证」,S06 Q-S06-1;生效官网随实例 DTO 下发;
                 授权主位/手贴兜底共用 —— cookie 类手贴驱动同样从官网取材料) -->
            <div v-if="formUsable && (flows.length > 0 || pasteKinds.length > 0)">
              <DriverWebsiteLink :website="selectedInstance?.website ?? null" />
            </div>
            <template v-if="formUsable && flows.length > 0">
              <UpstreamOAuthFlowPanel
                :instance-uid="form.instance_id"
                :oauth="oauthProviders"
                :captcha-gated="captchaGated"
                :label="form.label"
                :active="dialogOpen"
                @created="onOAuthCreated"
              />
            </template>
            <!-- FERMIUM_V1 D7(令⑧):手贴类 = 声明单源逐类型表单(TENNESSINE D1:
                 改独立 v-if = 授权主位之下的兜底位,业主 Q-1 拍板保留) -->
            <template v-if="formUsable && pasteKinds.length > 0">
              <Field v-if="pasteKinds.length > 1">
                <FieldLabel for="pc-kind">{{ t('provider.submissionType') }}</FieldLabel>
                <Select v-model="selectedPasteKind">
                  <SelectTrigger id="pc-kind" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="k in pasteKinds" :key="k" :value="k">
                      <span class="inline-flex items-center gap-2">
                        <MorphIcon :icon="credentialAcquisitionVisual(k)?.icon" reducedMotion="user" class="size-4" />
                        {{ credentialAcquisitionLabel(k) }}
                      </span>
                    </SelectItem>
                  </SelectContent>
                </Select>
              </Field>
              <!-- COPERNICIUM S02(G1-T3,令⑱):account_password 账号格退役
                   (custom 收口 api_key 单值;词面九类闭集保留,声明面窄化) -->
              <Field v-if="selectedPasteKind === 'cookie'">
                <!-- MENDELEVIUM_V1 D3(令④):Cookie 多行文本域(逐字保真,禁 trim) -->
                <FieldLabel for="pc-cookie" required>{{ t('provider.cookie') }}</FieldLabel>
                <Textarea id="pc-cookie" v-model="form.api_key" rows="4" autocomplete="off" data-testid="credential-cookie-input" />
              </Field>
              <Field v-else>
                <FieldLabel for="pc-key" required>
                  {{ credentialAcquisitionLabel(selectedPasteKind) }}
                </FieldLabel>
                <PasswordInput id="pc-key" v-model="form.api_key" autocomplete="off" />
              </Field>
              <!-- PROTACTINIUM_V1 D1(令①):凭证字段(驱动声明;身份材料随凭证行走) -->
              <DriverConfigForm
                v-if="credentialFields.length > 0"
                :fields="credentialFields"
                :model-value="fields"
                :i18n-raw="selectedInstance?.driver_i18n ?? null"
                :disabled="submitting"
                @update:model-value="(v: Record<string, unknown>) => (fields = v)"
              />
              <Button type="submit" :disabled="submitting">{{ t('provider.submitCredential') }}</Button>
            </template>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button type="button" variant="outline" @click="dialogOpen = false">{{ t('common.cancel') }}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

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
