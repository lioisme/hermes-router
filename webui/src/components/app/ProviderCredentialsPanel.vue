<script setup lang="ts">
/**
 * RADIUM_V1 D7：提供商凭据面板（第八十七次业主令⑥）。
 *
 * 唯一实现，两处消费：提供商详情 `?view=credentials`（作用域恒等于宿主 id）
 * 与全平台审核（`instanceId == null`，可筛选提供商与提交者）。
 * 密文明文永不出列表；reveal 是唯一且逐次审计的出口。
 */
import { CircleCheck, Eye, Gift, Info, Plus, RotateCcw, SquarePen, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { providerInstancesApi } from '@/api'
import type { ChannelBalanceDto, ClaimQuotaDto, EntityHealthDto, ProviderCredential, ProviderInstance, ProviderInstancesEnvelope } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useProviderDrivers } from '@/composables/useProviderDrivers'
import { useUiStore } from '@/stores/ui'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { t } from '@/locales'
import { providerName } from '@/lib/domain/driverLabels'
import { COL } from '@/lib/columns'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { BatchToolbar, CapacityStatus, DriverIcon, DriverWebsiteLink, FilterBar, FilterSelect, HealthBadge, KeyPlaintextDialog, KvRow, LoadingOverlay, MobileCard, MobileCardField, MobileCardList, PagerBar, RowActions, SearchInput, StackTable, TruncatedText, UpstreamOAuthFlowPanel } from '@/lib/components'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'
import PasswordInput from '@/components/app/PasswordInput.vue'
import { EMPTY_VALUE, formatEpochSeconds } from '@/lib/format'
import { PAGE_SIZE_DEFAULT } from '@/lib/list'
import { credentialAcquisitionLabel, credentialAcquisitionVisual } from '@/lib/domain/credentialAcquisition'
import { notifyError, notifySuccess } from '@/lib/notify'
import { mintTracelessAliyunCaptcha } from '@/lib/aliyun-captcha'
import { Progress } from '@/components/ui/progress'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Card, CardContent } from '@/components/ui/card'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

const props = withDefaults(defineProps<{ instanceId?: string | null }>(), {
  instanceId: null,
})

// AMERICIUM D11(令⑩):单提供商视图不需要 200 实例筛选器 —— 不拉这条请求;
// 只有全平台审核面(instanceId == null)才装载。
// TENNESSINE D2:单实例视图改取实例行(admin get)—— createDriver/createPasteKinds
// 的类型感知与授权面此前在此视图恒空(实例行缺位 ⇒ 驱动目录查不到),靠
// api_key 兜底标签掩盖;行在位后用户面/管理面同构(FERMIUM D7 意图补齐)。
const instancesHandle = useAsyncData(
  () => props.instanceId == null
    ? providerInstancesApi.list(1, 200)
    : providerInstancesApi
      .get(props.instanceId)
      .then(i => ({ provider_instances: [i], total: 1 }) satisfies ProviderInstancesEnvelope),
  {
    arrayKey: 'provider_instances',
    queryKey: ['radium-provider-options'],
    immediate: true,
  },
)
const instances = computed<ProviderInstance[]>(() => instancesHandle.data.value?.provider_instances ?? [])

/** 全局审核的本地筛选（'' = 全部）；单提供商视图恒等于宿主 id。 */
const filterInstance = ref('')
const filterSubmitter = ref('')
const instanceFilterOptions = computed(() => [
  { value: 'all', label: t('provider.allProviders') },
  ...instances.value.map(i => ({ value: String(i.id), label: providerName(i) })),
])

const effectiveInstance = computed<string | null>(() =>
  props.instanceId ?? (filterInstance.value === '' ? null : filterInstance.value),
)
// UNBIQUADIUM D5(WO-122 令④):创建弹层生效官网(实例行 `website` 随 admin get 下发)。
const createWebsite = computed(() =>
  instances.value.find(i => i.id === effectiveInstance.value)?.website ?? null,
)

// WO-123 令⑨:服务端分页(筛选变更回页 1;5s 轮询 = 重取当前视图)。
const ui = useUiStore()
const credPage = ref(1)
const credPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; credPage.value = 1 } })
const credTotal = computed(() => credentialsHandle.data.value?.total ?? 0)
const credentialsHandle = useAsyncData(
  () => providerInstancesApi.allCredentialsPaged({
    instance_uid: effectiveInstance.value ?? undefined,
    submitter: filterSubmitter.value.trim() || undefined,
    page: credPage.value,
    page_size: credPageSize.value,
  }),
  { arrayKey: 'provider_credentials', refetchInterval: 30_000 },
)
watch([filterInstance, filterSubmitter], () => { credPage.value = 1 })
const credentials = computed<ProviderCredential[]>(() => credentialsHandle.data.value?.provider_credentials ?? [])

// ── UNQUADNILIUM_V1 令④追补:领取额度(前端加载人机验证窗口)────────
// 能力位单源 = 驱动目录 capabilities.claim_quota(行随 driver_name 归属,
// 禁按驱动 id 特判)。流程 = 取上游风控配置 → enabled 则弹官方滑块(用户解,
// 一次性验证串)→ 验证串随领取上送;失败分类如实提示(3007 = 验证码未过可重试;
// 1003 = 已领过;1005 = 当日额度用尽)。能力位复用驱动目录(useProviderDrivers)。
function rowClaimable(row: ProviderCredential): boolean {
  return !!drivers.value.find(d => d.name === row.driver_name)?.capabilities?.claim_quota
}
async function claimRow(row: ProviderCredential) {
  busyId.value = row.id
  try {
    const config = await providerInstancesApi.adminClaimCaptchaConfig(row.id)
    const claim = (captcha_verify_param?: string) =>
      providerInstancesApi.adminCredentialClaim(row.id, { captcha_verify_param, captcha_region: config.region })
    const finish = (r: ClaimQuotaDto) => {
      if (r.claimed) notifySuccess('provider.claimQuotaDone')
      else if (r.already_claimed) notifySuccess('provider.claimQuotaAlready')
      else notifyError(new Error(r.message))
    }
    if (config.enabled) {
      // 主路:静默铸造(无痕验证;不弹滑块、不需要用户操作)—— 滑块回调给的
      // 裸 JSON 上游拒收(3007,真机双实证);无痕 success 才给上游认的串。
      // 铸造失败(上游风控要求交互)⇒ 降级为官方滑块流程(用户拖一次)。
      try {
        const verifyParam = await mintTracelessAliyunCaptcha({ region: config.region, prefix: config.prefix, sceneId: config.sceneId })
        finish(await claim(verifyParam))
      }
      catch (mintError) {
        // 铸造失败 = 如实吐司(禁降级到必然 3007 的滑块路径:滑块回调给的
        // 裸 JSON 上游拒收,真机双实证)。
        notifyError(mintError)
      }
    }
    else {
      finish(await claim())
    }
    reload()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

const busyId = ref<string | null>(null)
const healthBusy = ref<string | null>(null)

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

async function resetHealth(row: ProviderCredential) {
  const ok = await useConfirm().ask({
    title: t('health.reset'),
    body: row.label,
    confirmText: t('health.reset'),
  })
  if (!ok) return
  healthBusy.value = row.id
  try {
    await providerInstancesApi.resetAdminCredentialHealth(row.id)
    notifySuccess('health.resetDone')
    await credentialsHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    healthBusy.value = null
  }
}
const revealOpen = ref(false)
const revealed = ref<{ id: string; secret: string; key_hint: string } | null>(null)
/** WO-120 令①「查看详情」= 元数据弹层（不解密；明文出口恒为 reveal）。 */
const detailRow = ref<ProviderCredential | null>(null)
// UNTRIOCTIUM T12(WO-136 令①⑧):额度进度条 —— 详情弹层打开时按驱动能力位
// 拉取 balance(capabilities.query_balance 单源;禁按驱动 id 特判,FND-5)。
// balance = 可用余额(total − used),total = 总额度;进度 = used/total。
const detailBalance = ref<ChannelBalanceDto | null>(null)
const detailBalanceState = ref<'idle' | 'loading' | 'ok' | 'unsupported' | 'error'>('idle')
const detailBalancePct = computed(() => {
  const b = detailBalance.value
  if (!b?.total) return null
  const total = Number(b.total)
  const remaining = Number(b.balance)
  if (!Number.isFinite(total) || !Number.isFinite(remaining) || total <= 0) return null
  return Math.min(100, Math.max(0, Math.round(((total - remaining) / total) * 100)))
})
watch(detailRow, async (row) => {
  detailBalance.value = null
  detailBalanceState.value = 'idle'
  if (!row) return
  const capable = drivers.value.find(d => d.name === row.driver_name)?.capabilities?.query_balance
  if (!capable) return
  detailBalanceState.value = 'loading'
  try {
    detailBalance.value = await providerInstancesApi.adminCredentialBalance(row.channel_id, row.channel_credential_id)
    detailBalanceState.value = 'ok'
  } catch {
    detailBalanceState.value = 'error'
  }
})

// ── CALIFORNIUM_V1 D2(CF-06):admin 凭证三动作 —— 验证 / 编辑(改名+轮换) /
//    平台凭据粘贴创建。此前 admin 面只有启停+回看,排障须删了重建。 ──
const editOpen = ref(false)
const editSubmitting = ref(false)
const editTarget = ref<ProviderCredential | null>(null)
const editForm = ref({ label: '', secret: '', visibility: 'public' as 'private' | 'public' })
/** WO-120 令②:凭证值不得显示为空 —— 默认以 `key_hint` 掩码只读回显,
 *  点「替换」才进新值输入(未替换 = 不提交 secret,语义仍是「留空不改」)。 */
// UNTRIHEXIUM_V1 令④(2026-11-19):「只读 hint + replaceSecret 换空框」流程退役 ——
// 编辑打开即自动 reveal 预填(掩码呈现,眼睛切换明文);`editRevealed` = 本次已
// 揭示原文,提交时未改动 ⇒ 不发 secret(后端「缺省保留原密文」语义不变)。
const editRevealed = ref<string | null>(null)
/** 无变更时保存禁用(避免可点但静默早退)。 */
const editDirty = computed(() => {
  const target = editTarget.value
  if (!target) return false
  const label = editForm.value.label.trim()
  const secret = editForm.value.secret.trim()
  const rotated = secret !== '' && secret !== (editRevealed.value ?? '')
  return (label !== '' && label !== target.label)
    || rotated
    || editForm.value.visibility !== (target.visibility ?? 'public')
})
const createOpen = ref(false)
const createSubmitting = ref(false)
const createForm = ref({ label: '', api_key: '' })
// FERMIUM_V1 D7(令⑧):平台引导凭据创建 = 类型感知(驱动 credential_acquisition
// 手贴集单源;与用户面 CredentialsPage 同构,admin 面禁止再单 Key 假设)。
const { drivers } = useProviderDrivers()
const createDriver = computed(() => {
  const instance = instances.value.find(i => i.id === effectiveInstance.value)
  return drivers.value.find(d => d.name === instance?.driver_name) ?? null
})

/** LANTHANUM D10:行图标键 = 行 `driver_name` × 驱动注册表(单源 BrandIcon 渲染链;
 *  旧恒 null = 恒兜底图标,违反 DESIGN「凡呈现厂商身份处必挂 DriverIcon」呈现律)。 */
function driverIconKey(row: ProviderCredential): string | null {
  return drivers.value.find(d => d.name === row.driver_name)?.icon_key ?? null
}
const createPasteKinds = computed(() =>
  (createDriver.value?.credential_acquisition_detail ?? [])
    .filter(a => a.paste)
    .map(a => a.kind),
)
const createKind = ref('')
// TENNESSINE_V1 D2(立项审计 A4):管理端授权面 —— 平台凭证铸造与用户面**同构单源**
// (UpstreamOAuthFlowPanel;admin 前缀)。零手贴驱动(直回令牌流先例)此前经管理端
// UI 根本无法创建平台凭证(粘贴创建恒 422);数据源 = admin `oauth-providers`
// 读端点(serves_vendor 匹配,门面正确;captcha 位 = 驱动目录 credential_acquisition_detail)。
const createOauth = ref<{ id: string, flows: string[], sms_password_required?: boolean } | null>(null)
const createOauthFlows = computed<string[]>(() => createOauth.value?.flows ?? [])
/** 已链接驱动但既无铸造腿也无手贴面:显式诊断,禁止空对话框死路。 */
const createNoMethod = computed(() =>
  createOauthFlows.value.length === 0 && createPasteKinds.value.length === 0)
const createCaptchaGated = computed(() =>
  (createDriver.value?.credential_acquisition_detail ?? []).some(a => a.kind === 'captcha_gated'))

/** 打开创建对话框:取该实例铸造腿(零铸造腿 = null,呈现退化为纯手贴)。 */
function loadCreateOauth(): void {
  const uid = effectiveInstance.value
  createOauth.value = null
  if (!uid) return
  void providerInstancesApi.oauthProviders(uid, true)
    .then((env) => {
      const p = env.providers[0]
      createOauth.value = p ? { id: p.id, flows: p.flows } : null
    })
    .catch((e) => { notifyError(e) })
}

watch(createOpen, (open) => {
  if (open) {
    createKind.value = createPasteKinds.value[0] ?? ''
    loadCreateOauth()
  }
  else {
    createOauth.value = null
  }
})

function reload() {
  void credentialsHandle.run()
}

async function openEdit(row: ProviderCredential) {
  editTarget.value = row
  // UNQUADPENTIUM_V1 令③:可见性随行回填(缺省 public = 现行为)。
  editForm.value = { label: row.label, secret: '', visibility: row.visibility ?? 'public' }
  editRevealed.value = null
  editOpen.value = true
  // 令④:打开即 reveal 预填(失败 = 留空,提交空串由后端保留原密文兜底)
  try {
    const revealed = await providerInstancesApi.adminRevealCredential(row.id)
    if (editTarget.value?.id === row.id && editOpen.value) {
      editRevealed.value = revealed.secret
      editForm.value = { ...editForm.value, secret: revealed.secret }
    }
  }
  catch (e) {
    notifyError(e)
  }
}

async function submitEdit() {
  if (!editTarget.value || editSubmitting.value) return
  const label = editForm.value.label.trim()
  const secret = editForm.value.secret.trim()
  // 令④:预填后未改动 = 未轮换 ⇒ 不发 secret(与旧「留空 = 不改」语义等值)
  const rotated = secret !== '' && secret !== (editRevealed.value ?? '')
  const visibility = editForm.value.visibility
  if (!label && !rotated && visibility === (editTarget.value.visibility ?? 'public')) return
  editSubmitting.value = true
  try {
    await providerInstancesApi.adminUpdateCredential(editTarget.value.id, {
      ...(label ? { label } : {}),
      ...(rotated ? { secret } : {}),
      // UNQUADPENTIUM_V1 令③:可见性随编辑提交(变更才发;后端 None = 保留)。
      ...(visibility !== (editTarget.value.visibility ?? 'public') ? { visibility } : {}),
    })
    editOpen.value = false
    notifySuccess('common.updateSuccess')
    reload()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    editSubmitting.value = false
  }
}

async function validateRow(row: ProviderCredential) {
  busyId.value = row.id
  try {
    await providerInstancesApi.adminValidateCredential(row.id)
    notifySuccess('provider.validateOk')
    reload()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

async function submitCreate() {
  if (createSubmitting.value) return
  // cookie 秘密材料逐字保真(禁 trim);其余手贴类沿用 trim 语义
  const raw = createForm.value.api_key
  const api_key = (createKind.value === 'cookie' ? raw : raw.trim())
  if (!api_key || effectiveInstance.value == null) return
  if (createPasteKinds.value.length > 0 && !createKind.value) return
  createSubmitting.value = true
  try {
    await providerInstancesApi.adminCreateInstanceCredential(effectiveInstance.value, {
      api_key,
      label: createForm.value.label.trim() || undefined,
      auth_method: createKind.value || undefined,
    })
    createOpen.value = false
    createForm.value = { label: '', api_key: '' }
    notifySuccess('common.createSuccess')
    reload()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    createSubmitting.value = false
  }
}

/** TENNESSINE D2:授权铸造成功(共享面板 emitted)⇒ 关对话框 + 重取;
 *  通知/流态复位由 UpstreamOAuthFlowPanel 内聚。 */
function onCreated() {
  createOpen.value = false
  createForm.value = { label: '', api_key: '' }
  reload()
}

async function toggle(row: ProviderCredential, active: boolean) {
  busyId.value = row.id
  try {
    await providerInstancesApi.adminSetCredential(row.id, active)
    await credentialsHandle.applySnapshot<ProviderCredential>(
      c => c.id === row.id,
      c => ({ ...c, is_active: active }),
    )
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

async function reveal(row: ProviderCredential) {
  busyId.value = row.id
  try {
    revealed.value = await providerInstancesApi.adminRevealCredential(row.id)
    revealOpen.value = true
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

/** WO-120 令①「删除」（单行）：复用批量端点 action=delete，保留同一审计与级联语义。 */
async function removeRow(row: ProviderCredential) {
  const ok = await useConfirm().ask({
    title: t('provider.deleteCredentialTitle'),
    body: t('provider.deleteCredentialBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  busyId.value = row.id
  try {
    await providerInstancesApi.adminBatchCredentials({ action: 'delete', ids: [row.id] })
    notifySuccess('provider.credentialBatchDeleted', { deleted: 1 })
    await credentialsHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

// ── WO-118 令④:管理端凭证批量管理(SEABORGIUM D7 范式 = useBatchSelection +
//    BatchToolbar + 表头全选 + 行 Checkbox + v-memo;端点镜像用户面 batch,
//    无属主谓词 —— 全平台审核面批量价值即在此)。──
type BatchOp = 'enable' | 'disable' | 'delete'
const batch = useBatchSelection(() => credentials.value.map(c => c.id))
const batchBusy = ref(false)

async function runBatch(op: BatchOp) {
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
    const r = await providerInstancesApi.adminBatchCredentials({ action: op, ids })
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
</script>

<template>
  <Card>
    <CardContent class="flex flex-col gap-3 pt-6">
      <!-- UNHEXBIUM W1(令①):筛选行唯一容器 = FilterBar;尺寸一律官方缺省档 -->
      <FilterBar>
        <FilterSelect
          searchable
          v-if="instanceId == null"
          :model-value="filterInstance === '' ? 'all' : filterInstance"
          :options="instanceFilterOptions"
          :label="t('provider.providerFilter')"
          testid="provider-credentials-provider-filter"
          @update:model-value="(v) => {
            filterInstance = v === 'all' ? '' : v
            credentialsHandle.run()
          }"
        >
          <template #icon="{ option }">
            <DriverIcon
              v-if="option && option.value !== 'all'"
              :icon-key="instances.find(i => String(i.id) === option.value)?.icon_key ?? null"
              :label="providerName(instances.find(i => String(i.id) === option.value))"
              size="size-4"
            />
          </template>
        </FilterSelect>
        <SearchInput
          v-model="filterSubmitter"
          :placeholder="t('users.searchPlaceholder')"
          width="w-full sm:w-56"
        />
        <!-- SEABORGIUM_V1 D10(令⑩):独立刷新按钮移除(筛选/批量提交后自动 reload) -->
        <!-- CALIFORNIUM_V1 D2(CF-06):管理员代提交凭据(实例域;归属 = 操作管理员) -->
        <template #actions>
          <Button v-if="instanceId != null" data-testid="cred-create" @click="createOpen = true">
            <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
            {{ t('provider.addCredential') }}
          </Button>
        </template>
      </FilterBar>

      <BatchToolbar
        v-if="credentials.length > 0"
        :count="batch.count.value"
        :busy="batchBusy"
        @action="runBatch"
        @clear="batch.clear()"
      />
      <TablePanelSkeleton
        v-if="!credentialsHandle.loadedOnce.value && credentialsHandle.phase.value === 'loading'"
        bare
        :gap="3"
        :rows="PAGE_SIZE_DEFAULT"
        :toolbar="false"
      />
      <Empty v-else-if="credentialsHandle.phase.value === 'error'">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <Empty v-else-if="credentials.length === 0">
        <EmptyHeader>
          <EmptyTitle>{{ t('provider.credentialsEmpty') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <StackTable v-else :caption="t('provider.credentialsTitle')">
        <template #mobile>
          <MobileCardList :rows="credentials">
            <MobileCard
              v-for="row in credentials"
              :key="row.id"
              :title="instanceId == null ? (row.instance_display_name || row.label || EMPTY_VALUE) : (row.label || EMPTY_VALUE)"
              :testid="`credential-mobile-${row.id}`"
              :selected="batch.selected.value.has(row.id)"
            >
              <template #leading>
                <Checkbox
                  :model-value="batch.isSelected(row.id)"
                  :aria-label="row.label || row.id"
                  class="mt-0.5"
                  @update:model-value="() => batch.toggle(row.id)"
                />
                <DriverIcon v-if="instanceId == null" class="mt-0.5 shrink-0" :icon-key="driverIconKey(row)" :label="row.instance_display_name" size="size-4" />
              </template>
              <template #badge>
                <HealthBadge
                  :state="row.health?.state ?? 'active'"
                  :label="healthLabel(row.health)"
                  :detail="healthDetail(row.health)"
                />
              </template>
              <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                <MobileCardField v-if="instanceId == null" :label="t('provider.providerFilter')">
                  {{ row.instance_display_name }}
                </MobileCardField>
                <MobileCardField :label="t('provider.label')">
                  {{ row.label || EMPTY_VALUE }}
                </MobileCardField>
                <MobileCardField :label="t('provider.value')" span="full" mono>
                  {{ row.key_hint || EMPTY_VALUE }}
                </MobileCardField>
                <MobileCardField :label="t('provider.credentialType')">
                  {{ credentialAcquisitionLabel(row.auth_method) }}
                </MobileCardField>
                <MobileCardField :label="t('provider.submitter')">
                  {{ row.submitter_username || EMPTY_VALUE }}
                </MobileCardField>
                <MobileCardField :label="t('provider.validatedAt')">
                  {{ row.validated_at ? formatEpochSeconds(row.validated_at) : '—' }}
                </MobileCardField>
                <MobileCardField :label="t('provider.visibility')">
                  <Badge :variant="(row.visibility ?? 'public') === 'private' ? 'secondary' : 'outline'" class="text-xs">
                    {{ (row.visibility ?? 'public') === 'private' ? t('provider.visibilityPrivate') : t('provider.visibilityPublic') }}
                  </Badge>
                </MobileCardField>
              </div>
              <template #actions>
                <Switch
                  :model-value="row.is_active"
                  :disabled="busyId === row.id"
                  :aria-label="row.label"
                  @update:model-value="(v: boolean) => toggle(row, v)"
                />
                <RowActions :items="[
                  { key: 'validate', label: t('provider.validateCredential'), icon: CircleCheck, disabled: busyId === row.id, onSelect: () => validateRow(row) },
                  ...(row.health && row.health.state !== 'active'
                    ? [{ key: 'reset-health', label: t('health.reset'), icon: RotateCcw, disabled: healthBusy === row.id, onSelect: () => resetHealth(row) }]
                    : []),
                  ...(rowClaimable(row) ? [{ key: 'claim', label: t('provider.claimQuota'), icon: Gift, disabled: busyId === row.id, onSelect: () => claimRow(row) }] : []),
                  { key: 'detail', label: t('provider.credentialDetail'), icon: Info, onSelect: () => { detailRow = row } },
                  { key: 'reveal', label: t('provider.reveal'), icon: Eye, disabled: busyId === row.id, onSelect: () => reveal(row) },
                  { key: 'edit', label: t('provider.editCredentialTitle'), icon: SquarePen, onSelect: () => openEdit(row) },
                  { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, disabled: busyId === row.id, onSelect: () => removeRow(row) },
                ]" />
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
            <TableHead v-if="instanceId == null" :class="COL.text.cls" data-col-display="multi">{{ t('provider.providerFilter') }}</TableHead>
            <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">{{ t('provider.submitter') }}</TableHead>
            <TableHead :class="COL.text.cls" data-col-display="metric">{{ t('provider.credentialType') }}</TableHead>
            <TableHead :class="COL.text.cls" data-col-display="mono" data-col-priority="secondary">{{ t('provider.value') }}</TableHead>
            <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('provider.label') }}</TableHead>
            <TableHead :class="COL.datetime.cls" data-col-display="metric" data-col-priority="secondary">{{ t('provider.validatedAt') }}</TableHead>
            <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('health.title') }}</TableHead>
            <TableHead :class="COL.state.cls" data-col-display="control" data-col-kind="state">{{ t('provider.visibility') }}</TableHead>
            <TableHead :class="COL.state.cls" data-col-display="control" data-col-kind="state">{{ t('provider.status') }}</TableHead>
            <TableHead :class="COL.action.cls" />
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow
            v-for="row in credentials"
            :key="row.id"
            v-memo="[row, busyId === row.id, batch.selected.value.has(row.id), credentialsHandle.error.value]"
          >
            <TableCell :class="COL.check.cls">
              <Checkbox
                :model-value="batch.isSelected(row.id)"
                :aria-label="row.label || row.id"
                @update:model-value="() => batch.toggle(row.id)"
              />
            </TableCell>
            <TableCell v-if="instanceId == null" :class="COL.text.cls">
              <!-- DUBNIUM_V1 D2(令②):提供商列 = 图标+名称,编号不上面。
                   LANTHANUM D10(TG12「所有提供商展示位置显示驱动图标」):恒兜底
                   `icon-key=null` 退役 → 行 `driver_name` × 驱动注册表解析真图标。 -->
              <span class="inline-flex items-center gap-1.5">
                <DriverIcon :icon-key="driverIconKey(row)" :label="row.instance_display_name" size="size-4" />
                <span class="text-sm">{{ row.instance_display_name }}</span>
              </span>
            </TableCell>
            <TableCell :class="[COL.text.cls, 'min-w-0 overflow-hidden']">
              <!-- WO-123 令⑤:提交者仅显示用户名,不显示 UUID(字段保留供按提交者筛选) -->
              <TruncatedText class="text-sm" :text="row.submitter_username" />
            </TableCell>
            <TableCell :class="COL.text.cls">
              <!-- DUBNIUM_V1 D2(令②):认证方式列纯文字,去图标 -->
              <span class="text-xs">{{ credentialAcquisitionLabel(row.auth_method) }}</span>
            </TableCell>
            <TableCell :class="COL.text.cls">
              <!-- DUBNIUM_V1 D2(令②):Value 列不标注认证方式,只留脱敏值 -->
              <TruncatedText class="font-mono text-xs" :text="row.key_hint || EMPTY_VALUE" />
            </TableCell>
            <TableCell :class="COL.name.cls + ' font-medium'">
              <span class="flex min-w-0 items-center gap-2">
                <TruncatedText class="text-sm" :text="row.label" />
              </span>
            </TableCell>
            <TableCell :class="COL.datetime.cls">
              <span class="text-xs whitespace-nowrap">
                {{ row.validated_at ? formatEpochSeconds(row.validated_at) : '—' }}
              </span>
            </TableCell>
            <TableCell :class="COL.badge.cls">
              <HealthBadge
                :state="row.health?.state ?? 'active'"
                :label="healthLabel(row.health)"
                :detail="healthDetail(row.health)"
              />
            </TableCell>
            <TableCell :class="COL.state.cls">
              <!-- UNQUADPENTIUM_V1 令③:可见性徽标(私有/公开;编辑对话框内切换) -->
              <Badge :variant="(row.visibility ?? 'public') === 'private' ? 'secondary' : 'outline'" class="text-xs">
                {{ (row.visibility ?? 'public') === 'private' ? t('provider.visibilityPrivate') : t('provider.visibilityPublic') }}
              </Badge>
            </TableCell>
            <TableCell :class="COL.state.cls">
              <!-- UNBIQUADIUM D3(WO-122 令⑥):状态列只留开关(容量在详情弹层) -->
              <Switch
                :model-value="row.is_active"
                :disabled="busyId === row.id"
                :aria-label="row.label"
                @update:model-value="(v: boolean) => toggle(row, v)"
              />
            </TableCell>
            <TableCell :class="COL.action.cls">
              <!-- WO-120 令①:六项序 = 验证连通性、领取额度(令④追补②:点击 → 弹
                   官方人机验证滑块窗口,验证串随领取上送;能力位单源 = 驱动目录
                   capabilities.claim_quota)、查看详情、查看凭证、编辑凭证、删除 -->
              <RowActions :items="[
                { key: 'validate', label: t('provider.validateCredential'), icon: CircleCheck, disabled: busyId === row.id, onSelect: () => validateRow(row) },
                ...(row.health && row.health.state !== 'active'
                  ? [{ key: 'reset-health', label: t('health.reset'), icon: RotateCcw, disabled: healthBusy === row.id, onSelect: () => resetHealth(row) }]
                  : []),
                ...(rowClaimable(row) ? [{ key: 'claim', label: t('provider.claimQuota'), icon: Gift, disabled: busyId === row.id, onSelect: () => claimRow(row) }] : []),
                { key: 'detail', label: t('provider.credentialDetail'), icon: Info, onSelect: () => { detailRow = row } },
                { key: 'reveal', label: t('provider.reveal'), icon: Eye, disabled: busyId === row.id, onSelect: () => reveal(row) },
                { key: 'edit', label: t('provider.editCredentialTitle'), icon: SquarePen, onSelect: () => openEdit(row) },
                { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, disabled: busyId === row.id, onSelect: () => removeRow(row) },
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
      <LoadingOverlay :active="credentialsHandle.loadedOnce.value && credentialsHandle.phase.value === 'loading'" />
    </CardContent>

    <!-- WO-120 令①:查看详情 = 元数据弹层（不解密；明文出口恒为「查看凭证」reveal） -->
    <Dialog :open="detailRow !== null" @update:open="(v: boolean) => { if (!v) detailRow = null }">
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>{{ t('provider.credentialDetail') }}</DialogTitle>
        </DialogHeader>
        <div v-if="detailRow" class="flex flex-col gap-3 text-sm" data-testid="credential-detail">
          <KvRow :label="t('provider.label')"><span class="font-medium">{{ detailRow.label || EMPTY_VALUE }}</span></KvRow>
          <KvRow :label="t('provider.providerFilter')">
            <span class="inline-flex items-center gap-1.5">
              <DriverIcon :icon-key="driverIconKey(detailRow)" :label="detailRow.instance_display_name" size="size-4" />
              {{ detailRow.instance_display_name }}
            </span>
          </KvRow>
          <KvRow :label="t('provider.submitter')">
            <!-- WO-123 令⑤:仅用户名,UUID 不上呈现面 -->
            <span class="text-xs">{{ detailRow.submitter_username }}</span>
          </KvRow>
          <KvRow :label="t('provider.credentialType')"><span>{{ credentialAcquisitionLabel(detailRow.auth_method) }}</span></KvRow>
          <KvRow :label="t('provider.accountKey')"><span class="font-mono text-xs">{{ detailRow.account_key || EMPTY_VALUE }}</span></KvRow>
          <KvRow :label="t('provider.value')"><span class="font-mono text-xs">{{ detailRow.key_hint || EMPTY_VALUE }}</span></KvRow>
          <!-- UNTRIOCTIUM T12(令①⑧):额度进度条(used/total;能力位驱动通用呈现) -->
          <KvRow v-if="detailBalanceState === 'ok' && detailBalance" :label="t('provider.quotaUsage')">
            <div class="flex w-full flex-col gap-1.5">
              <Progress v-if="detailBalancePct !== null" :model-value="detailBalancePct" class="h-2" data-testid="credential-quota-bar" />
              <span class="text-xs font-mono">
                {{ detailBalance.balance }} / {{ detailBalance.total ?? EMPTY_VALUE }} {{ detailBalance.currency }}
                <template v-if="detailBalancePct !== null">（{{ detailBalancePct }}%）</template>
              </span>
            </div>
          </KvRow>
          <KvRow v-else-if="detailBalanceState === 'loading'" :label="t('provider.quotaUsage')">
            <Skeleton class="h-2 w-full" />
          </KvRow>
          <KvRow v-else-if="detailBalanceState === 'error'" :label="t('provider.quotaUsage')">
            <span class="text-xs text-muted-foreground">{{ t('provider.quotaFetchFailed') }}</span>
          </KvRow>
          <KvRow :label="t('provider.validatedAt')">
            <span class="text-xs">{{ detailRow.validated_at ? formatEpochSeconds(detailRow.validated_at) : '—' }}</span>
          </KvRow>
          <KvRow :label="t('provider.expiresAt')">
            <span class="text-xs">{{ detailRow.expires_at ? formatEpochSeconds(detailRow.expires_at) : EMPTY_VALUE }}</span>
          </KvRow>
          <KvRow :label="t('common.status')">
            <Badge :variant="detailRow.is_active ? 'default' : 'secondary'">
              {{ detailRow.is_active ? t('status.active') : t('status.inactive') }}
            </Badge>
          </KvRow>
          <KvRow :label="t('provider.capacityTitle')">
            <CapacityStatus :capacity="detailRow.capacity" compact />
          </KvRow>
        </div>
        <DialogFooter class="mt-6">
          <Button type="button" variant="outline" @click="detailRow = null">{{ t('common.close') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- CALIFORNIUM_V1 D2(CF-06):编辑(改名 + 轮换;secret 留空 = 不改) -->
    <Dialog :open="editOpen" @update:open="(v: boolean) => (editOpen = v)">
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>{{ t('provider.editCredentialTitle') }}</DialogTitle>
        </DialogHeader>
        <form @submit.prevent="submitEdit">
          <FieldGroup>
            <Field>
              <FieldLabel for="cred-edit-label">{{ t('provider.label') }}</FieldLabel>
              <Input id="cred-edit-label" v-model="editForm.label" />
            </Field>
            <Field>
              <!-- UNQUADPENTIUM_V1 令③:可见性(private = 仅权利人可被撮合) -->
              <FieldLabel for="cred-edit-visibility">{{ t('provider.visibility') }}</FieldLabel>
              <Select v-model="editForm.visibility">
                <SelectTrigger id="cred-edit-visibility" data-testid="cred-edit-visibility">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="public">{{ t('provider.visibilityPublic') }}</SelectItem>
                  <SelectItem value="private">{{ t('provider.visibilityPrivate') }}</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="cred-edit-secret">{{ t('provider.editSecretLabel') }}</FieldLabel>
              <!-- UNTRIHEXIUM_V1 令④(2026-11-19):编辑打开即 reveal 预填进
                   PasswordInput(默认掩码,眼睛切换明文);「只读 hint + replaceSecret
                   换空框」流程退役。改值 = 轮换(rotateWarn 提示保留)。 -->
              <PasswordInput
                id="cred-edit-secret"
                v-model="editForm.secret"
                autocomplete="new-password"
                data-testid="cred-edit-secret"
              />
              <p class="text-xs text-muted-foreground">{{ t('provider.rotateWarn') }}</p>
            </Field>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button type="button" variant="outline" @click="editOpen = false">{{ t('common.cancel') }}</Button>
            <Button type="submit" :disabled="editSubmitting || !editDirty">{{ t('common.save') }}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- CALIFORNIUM_V1 D2(CF-06):管理员代提交凭据(归属 = 操作管理员;提交前真验证) -->
    <Dialog :open="createOpen" @update:open="(v: boolean) => (createOpen = v)">
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>{{ t('provider.addCredential') }}</DialogTitle>
        </DialogHeader>
        <form @submit.prevent="submitCreate">
          <FieldGroup>
            <Alert v-if="createNoMethod" variant="destructive" data-testid="provider-credential-method-missing">
              <AlertDescription>
                {{ t('provider.credentialMethodMissing', { driver: createDriver?.name ?? '' }) }}
              </AlertDescription>
            </Alert>
            <!-- UNBIQUADIUM D5(WO-122 令④):一键跳官网创建凭证(词面 = 令⑰「前往获取凭证」,S06 Q-S06-1;
                 生效官网 = 实例 config > 驱动内置,后端解析;授权/手贴共用位) -->
            <DriverWebsiteLink :website="createWebsite" />
            <Field>
              <FieldLabel for="cred-create-label">{{ t('provider.label') }}</FieldLabel>
              <Input id="cred-create-label" v-model="createForm.label" placeholder="platform" />
            </Field>
            <!-- TENNESSINE_V1 D2(令①②):授权主位 —— 与用户面 CredentialsPage 同构
                 单源(共享 UpstreamOAuthFlowPanel);零手贴驱动(直回令牌流先例)的
                 平台凭证唯一创建入口,混合驱动与手贴位共存 -->
            <template v-if="createOauthFlows.length > 0">
              <UpstreamOAuthFlowPanel
                :instance-uid="effectiveInstance ?? ''"
                :oauth="createOauth"
                :captcha-gated="createCaptchaGated"
                :label="createForm.label"
                :active="createOpen"
                admin
                @created="onCreated"
              />
            </template>
            <!-- FERMIUM_V1 D7(令⑧):类型感知 —— 声明手贴集 > 1 时出类型选择器;
                 TENNESSINE D2:整段收进手贴位守卫(零手贴驱动不再渲染必填假格) -->
            <template v-if="createPasteKinds.length > 0">
            <Field v-if="createPasteKinds.length > 1">
              <FieldLabel for="cred-create-kind">{{ t('provider.submissionType') }}</FieldLabel>
              <Select v-model="createKind">
                <SelectTrigger id="cred-create-kind" class="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="k in createPasteKinds" :key="k" :value="k">
                    <span class="inline-flex items-center gap-2">
                      <MorphIcon :icon="credentialAcquisitionVisual(k)?.icon" reducedMotion="user" class="size-4" />
                      {{ credentialAcquisitionLabel(k) }}
                    </span>
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <!-- COPERNICIUM S02(G1-T3,令⑱):account_password 账号格退役
                 (custom 收口 api_key 单值;与用户面 CredentialsPage 同律) -->
            <Field v-if="createKind === 'cookie'">
              <!-- MENDELEVIUM_V1 D3(令④):Cookie 多行文本域(逐字保真) -->
              <FieldLabel for="cred-create-cookie" required>{{ t('provider.cookie') }}</FieldLabel>
              <Textarea id="cred-create-cookie" v-model="createForm.api_key" rows="4" autocomplete="off" />
            </Field>
            <Field v-else>
              <FieldLabel for="cred-create-key" required>
                {{ credentialAcquisitionLabel(createKind || 'api_key') }}
              </FieldLabel>
              <PasswordInput id="cred-create-key" v-model="createForm.api_key" autocomplete="new-password" required />
            </Field>
            </template>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button type="button" variant="outline" @click="createOpen = false">{{ t('common.cancel') }}</Button>
            <Button v-if="createPasteKinds.length > 0" type="submit" :disabled="createSubmitting">{{ t('common.create') }}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- DARMSTADTIUM Q-1(业主拍板):reveal 明文弹层收敛 KeyPlaintextDialog 单载体
         (呈现/复制分离 + 关闭即离态 = 明文摘除,禁裸 pre 驻留) -->
    <KeyPlaintextDialog
      :open="revealOpen"
      :title="t('provider.revealTitle')"
      :value="revealed?.secret ?? null"
      @update:open="(v: boolean) => { revealOpen = v; if (!v) revealed = null }"
    />
  </Card>
</template>
