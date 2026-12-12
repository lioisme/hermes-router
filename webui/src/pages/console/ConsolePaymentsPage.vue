<script setup lang="ts">
/**
 * 支付治理台(BISMUTH_V1):RUBIDIUM_V1 D1 起住 `/console/commerce/payments/:tab`(Tab 身份在路径段,V115)。
 * 三分区 = 支付通道(kind 闭集 epay|gmpay / 凭据仅经 reveal)/ 订单台账 /
 * 通知尝试。单实体写快照契约 `{provider:{…}}`(ATLAS D3)行级就地更新;
 * 手工补单四重约束落在后端(AC-19),前端只呈现 force 确认。
 */
import { computed, ref, watch } from 'vue'
import { notifyError, notifySuccess } from '@/lib/notify'
import { copyText } from '@/lib/copy'
import { paymentAdminApi } from '@/api'
import type { AdminWithdrawalDto, PaymentProviderAdminDto, PaymentProviderKind, PaymentOrderDto } from '@/api'
import { t, type MessageKey } from '@/locales'
import { useAsyncData } from '@/composables/useAsyncData'
import { useConfirm } from '@/composables/useConfirm'
import { EMPTY_VALUE, formatDateTime, formatEpochSeconds } from '@/lib/format'
import { formatUsd } from '@/lib/money'
import { COL } from '@/lib/columns'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { Activity, Ban, Banknote, CreditCard, EllipsisVertical, Eye, FileText, Pencil, RefreshCw, Trash2, TriangleAlert, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { AppTooltip, FilterBar, LoadingButton, LoadingOverlay, PageHeader, PasswordInput, SecretTextarea, TablePanelSkeleton, WalletLedgerPanel } from '@/lib/components'
import { PagerBar } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Field, FieldLabel } from '@/components/ui/field'
import { Switch } from '@/components/ui/switch'
// YTTERBIUM_V1 D7(业主令⑦):行操作收纳菜单按钮(同 ProvidersPage 范式)
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Textarea } from '@/components/ui/textarea'
import { StackTable } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { PaymentSettingsCard } from '@/lib/components'
import { useUiStore } from '@/stores/ui'
import { useTabView } from '@/composables/useTabView'

const ui = useUiStore()
const { ask } = useConfirm()

// WO-153 令③/④:支付参数(收款开关/额度/折算率)自「商贸」页迁入本页 ——
// 收款治理 = 一个域,一个宿主;兑换码是另一个域(独立一级条目)。
const TABS = ['providers', 'orders', 'withdrawals', 'attempts', 'wallet', 'settings'] as const
// SAMARIUM_V1 D8(业主要求⑥):kind 清单 = **服务端注册表下发**
// (`GET /admin/payment-drivers`;新建通道下拉吃这里,前端零第二份协议名单);
// KIND_SPEC 是各驱动的**凭据位声明表**(呈现装配,非 kind 闭集)。
const driversHandle = useAsyncData(signal => paymentAdminApi.drivers(signal))
const KINDS = computed<string[]>(() => driversHandle.data.value?.map(d => d.kind) ?? [])
// BROMINE_V1 D8（令⑨）：Tab = 同界面视图；`?view=` 只作深链镜像（replace 不产生历史）。
const { tab } = useTabView(TABS, 'providers')

// ── 支付通道 ────────────────────────────────────────────────────────────────
const providersHandle = useAsyncData(signal => paymentAdminApi.listProviders(signal))
watch(() => providersHandle.error.value, (e) => { if (e) notifyError(e) })

const dialogOpen = ref(false)
const revealPendingId = ref<number | null>(null)
const revealFailed = ref(false)
const editId = ref<number | null>(null)

/**
 * 方言 → 该协议的凭据位(声明表,零 if 森林)。`paramsKey` = 应用身份在 `params` 里的
 * 键名(微信 `appid` / 支付宝 `app_id`,两方言字面不同 ⇒ 由表给,不在模板里拼);
 * `secretLabelKey` = 「商户密钥」这一位在各方言里的真名(微信 = APIv3 密钥,
 * 支付宝 = **支付宝公钥** —— 存进密文列但不是秘密,标错就是误导)。
 */
const KIND_SPEC: Record<PaymentProviderKind, {
  paramsKey: 'appid' | 'app_id' | null
  serialNo: boolean
  privateKey: boolean
  /** 收款资产两枚可选位（UNHEXTRIUM W5：gmpay/epay 同进同出；其余方言不渲染） */
  chain: boolean
  secretLabelKey: MessageKey
}> = {
  epay: { paramsKey: null, serialNo: false, privateKey: false, chain: true, secretLabelKey: 'payment.colSecret' },
  gmpay: { paramsKey: null, serialNo: false, privateKey: false, chain: true, secretLabelKey: 'payment.colSecret' },
  wechat: { paramsKey: 'appid', serialNo: true, privateKey: true, chain: false, secretLabelKey: 'payment.secretWechat' },
  alipay: { paramsKey: 'app_id', serialNo: false, privateKey: true, chain: false, secretLabelKey: 'payment.secretAlipay' },
}
const emptyForm = () => ({
  kind: 'gmpay' as PaymentProviderKind,
  name: '',
  api_base_url: '',
  pid: '',
  secret: '',
  private_key: '',
  app_id: '',
  serial_no: '',
  currency: 'usd',
  network: '',
  token: '',
  notify_allow_cidrs: '',
})
const form = ref(emptyForm())
const formBusy = ref(false)
const kindSpec = computed(
  () =>
    KIND_SPEC[form.value.kind] ?? {
      paramsKey: null,
      serialNo: false,
      privateKey: false,
      chain: false,
      secretLabelKey: 'payment.colSecret' as MessageKey,
    },
)

/** 用户主动输入新 secret = 覆盖旧密文，解除 reveal 失败的保存锁。 */
function onSecretInput() {
  if (form.value.secret.trim()) revealFailed.value = false
}

function openCreate() {
  editId.value = null
  revealPendingId.value = null
  revealFailed.value = false
  form.value = emptyForm()
  dialogOpen.value = true
}

function openEdit(p: PaymentProviderAdminDto) {
  const spec = KIND_SPEC[p.kind]
  editId.value = p.id
  form.value = {
    ...emptyForm(),
    kind: p.kind,
    name: p.name,
    api_base_url: p.api_base_url,
    pid: p.pid,
    currency: p.currency,
    network: p.network,
    token: p.token,
    notify_allow_cidrs: p.notify_allow_cidrs,
    app_id: spec.paramsKey ? p.params?.[spec.paramsKey] ?? '' : '',
    serial_no: p.params?.serial_no ?? '',
  }
  revealFailed.value = false
  revealPendingId.value = p.id
  dialogOpen.value = true
  // ASTATINE_V1 D4（令④）：编辑回填 —— secret 与 private_key 分列密文。
  // 回读失败 ⇒ fail-closed（禁保存），不把「留空=保留」伪装成已回填。
  void (async () => {
    try {
      const creds = await paymentAdminApi.revealProvider(p.id)
      if (editId.value !== p.id || !dialogOpen.value) return
      // 用户可能已先手输入新值：只回填空位，避免回读覆盖输入。
      if (!form.value.secret) form.value.secret = creds.secret
      if (!form.value.private_key) form.value.private_key = creds.private_key ?? ''
      revealFailed.value = false
    }
    catch (e) {
      if (editId.value === p.id && dialogOpen.value) revealFailed.value = true
      notifyError(e)
    }
    finally {
      if (revealPendingId.value === p.id) revealPendingId.value = null
    }
  })()
}

/** 必填位由 kind 决定(与后端 `validate_provider` 同尺;缺件在提交前就出禁用态) */
const formInvalid = computed(() => {
  const f = form.value
  const s = kindSpec.value
  if (!f.name.trim() || !f.api_base_url.trim()) return true
  if (f.kind !== 'alipay' && !f.pid.trim()) return true
  if (s.paramsKey && !f.app_id.trim()) return true
  if (s.serialNo && !f.serial_no.trim()) return true
  if (editId.value !== null && revealFailed.value) return true
  // 编辑态 secret 已回填；清空 = 拒绝，不允许空串覆盖旧密文。
  if (!f.secret.trim()) return true
  if (s.privateKey && !f.private_key.trim()) return true
  // UNHEXTRIUM W5：token/network 成对（后端写入口同判）
  if (s.chain && f.token.trim().length > 0 !== f.network.trim().length > 0) return true
  return false
})

/**
 * 载荷:留空位一律**不带**(三态 PATCH 的「不动」由缺省表达)。`params` 只在有身份位
 * 的方言带 ⇒ epay/gmpay 提交不会把空对象写成「已配置」。
 */
function providerPayload() {
  const f = form.value
  const s = kindSpec.value
  const params = s.paramsKey
    ? { [s.paramsKey]: f.app_id.trim(), ...(s.serialNo ? { serial_no: f.serial_no.trim() } : {}) }
    : undefined
  return {
    kind: f.kind,
    name: f.name,
    api_base_url: f.api_base_url,
    pid: f.pid,
    secret: f.secret,
    private_key: f.private_key,
    params,
    // 资产/币种只对支持它的方言下发；wechat/alipay 由后端 kind 约束恒 cny
    ...(s.chain
      ? { currency: f.currency, network: f.network, token: f.token }
      : {}),
    notify_allow_cidrs: f.notify_allow_cidrs,
  }
}

async function submitProvider() {
  if (formInvalid.value) return
  formBusy.value = true
  try {
    const row = editId.value === null
      ? await paymentAdminApi.createProvider(providerPayload())
      : await paymentAdminApi.updateProvider(editId.value, providerPayload())
    providersHandle.patchItem((p: PaymentProviderAdminDto) => p.id === row.id, () => row)
    notifySuccess(editId.value === null ? 'payment.created' : 'payment.saved')
    dialogOpen.value = false
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    formBusy.value = false
  }
}

async function toggleProvider(p: PaymentProviderAdminDto, enabled: boolean) {
  try {
    const row = await paymentAdminApi.updateProvider(p.id, { enabled })
    providersHandle.patchItem((q: PaymentProviderAdminDto) => q.id === row.id, () => row)
  }
  catch (e) {
    notifyError(e)
  }
}

async function revealProvider(p: PaymentProviderAdminDto) {
  // 取密钥(HTTP 失败)与写剪贴板(本地失败)**分 try**:旧形同 try ⇒ 剪贴板被拒
  // 会被误报成取密钥失败,且明文揭示成功却提示失败(FULLVALIDATION_V1 D1 同族)。
  let secret: string
  try {
    secret = (await paymentAdminApi.revealProvider(p.id)).secret
  }
  catch (e) {
    notifyError(e)
    return
  }
  // 明文只坐一次性动作(复制到剪贴板 + toast),禁驻留 DOM(V84/PN1 同纪律);
  // 剪贴板走单源 `copyText`(能力探测 + 非安全上下文旧路径兜底 + 只出具体失败文案)。
  await copyText(secret, { okKey: 'payment.revealCopied' })
}

async function probeProvider(p: PaymentProviderAdminDto) {
  try {
    const res = await paymentAdminApi.probeProvider(p.id)
    notifySuccess(res.ok ? 'payment.probeOk' : 'payment.probeFailed')
  }
  catch (e) {
    notifyError(e)
  }
}

async function deleteProvider(p: PaymentProviderAdminDto) {
  const ok = await ask({ title: t('payment.deleteTitle'), body: t('payment.deleteBody'), destructive: true })
  if (!ok) return
  try {
    await paymentAdminApi.deleteProvider(p.id)
    providersHandle.removeItem((q: PaymentProviderAdminDto) => q.id === p.id)
    notifySuccess('payment.deleted')
  }
  catch (e) {
    notifyError(e)
  }
}

// ── 订单台账 ────────────────────────────────────────────────────────────────
const ordersPage = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: (v) => { ui.listPageSize = v; ordersPage.value = 1 } })
const ordersHandle = useAsyncData(
  signal => paymentAdminApi.listOrders(ordersPage.value, pageSize.value, {}, signal),
  { arrayKey: 'payment_orders' },
)
const ordersTotal = computed(() => ordersHandle.data.value?.total ?? 0)
watch(() => ordersHandle.error.value, (e) => { if (e) notifyError(e) })

// UNTRIHEXIUM_V1 令⑧(2026-11-19):写操作 = 行级原位更新(零整列表重取)。
// 订单终态转移确定(reconcile/settle ⇒ settled,cancel ⇒ canceled),无单行
// 快照端点 ⇒ 本地按闭集真值 patch(状态闭集 = PaymentTopupStatus)。
function patchOrderStatus(id: number, status: PaymentOrderDto['status']): void {
  void ordersHandle.applySnapshot<PaymentOrderDto>(row => row.id === id, row => ({ ...row, status }))
}

async function reconcileOrder(o: PaymentOrderDto) {
  try {
    const res = await paymentAdminApi.reconcile(o.id)
    notifySuccess(res.settled ? 'payment.reconciled' : 'payment.notPaidYet')
    if (res.settled) patchOrderStatus(o.id, 'settled')
  }
  catch (e) {
    notifyError(e)
  }
}

const manualTarget = ref<PaymentOrderDto | null>(null)
const manualTradeNo = ref('')
const manualBusy = ref(false)

async function submitManual() {
  const target = manualTarget.value
  if (!target || !manualTradeNo.value.trim()) return
  manualBusy.value = true
  try {
    const res = await paymentAdminApi.settleManual(target.id, manualTradeNo.value.trim(), true)
    notifySuccess(res.outcome === 'settled_unfulfilled' ? 'payment.settledUnfulfilled' : 'payment.reconciled')
    manualTarget.value = null
    manualTradeNo.value = ''
    patchOrderStatus(target.id, 'settled')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    manualBusy.value = false
  }
}

async function cancelOrder(o: PaymentOrderDto) {
  const ok = await ask({ title: t('payment.cancelTitle'), body: t('payment.cancelBody'), destructive: true })
  if (!ok) return
  try {
    await paymentAdminApi.cancel(o.id)
    patchOrderStatus(o.id, 'canceled')
    notifySuccess('payment.canceled')
  }
  catch (e) {
    notifyError(e)
  }
}

// ── 通知尝试 ────────────────────────────────────────────────────────────────
const attemptsPage = ref(1)
const attemptsHandle = useAsyncData(signal =>
  paymentAdminApi.listAttempts(attemptsPage.value, pageSize.value, signal), { arrayKey: 'attempts' })
const attemptsTotal = computed(() => attemptsHandle.data.value?.total ?? 0)
watch(() => attemptsHandle.error.value, (e) => { if (e) notifyError(e) })

const ordersRows = computed(() => ordersHandle.data.value?.payment_orders ?? [])
const attemptsRows = computed(() => attemptsHandle.data.value?.attempts ?? [])

// ── 提现处理队列(FERRUM_V1 D7;Q-2 人工打款 MVP)─────────────────────────
// 缺省只看待处理(requested);状态筛选三值闭集,与后端 `invalid_withdrawal_status` 同域。
const wdStatus = ref<'requested' | 'paid' | 'rejected' | 'all'>('requested')
const wdPage = ref(1)
const wdHandle = useAsyncData(signal =>
  paymentAdminApi.listWithdrawals(
    wdStatus.value === 'all' ? undefined : wdStatus.value,
    wdPage.value,
    pageSize.value,
    signal,
  ), { arrayKey: 'withdrawals' })
const wdRows = computed(() => wdHandle.data.value?.withdrawals ?? [])
const wdTotal = computed(() => wdHandle.data.value?.total ?? 0)
watch(() => wdHandle.error.value, (e) => { if (e) notifyError(e) })
watch(wdStatus, () => { wdPage.value = 1; void wdHandle.run() })

const payTarget = ref<AdminWithdrawalDto | null>(null)
/** 令⑧:提现单行快照原位替换;脱离当前状态筛选面(role=状态过滤)则原位移除 */
function patchWithdrawalRow(row: AdminWithdrawalDto): void {
  if (wdStatus.value && row.status !== wdStatus.value) {
    wdHandle.removeItem<AdminWithdrawalDto>(r => r.id === row.id)
    return
  }
  void wdHandle.applySnapshot<AdminWithdrawalDto>(r => r.id === row.id, () => row)
}

const payPspRef = ref('')
const payBusy = ref(false)

async function submitPayout() {
  const target = payTarget.value
  if (!target || payBusy.value) return
  payBusy.value = true
  try {
    const row = await paymentAdminApi.payWithdrawal(target.id, payPspRef.value)
    notifySuccess('payment.withdrawPaidToast', { no: row.withdrawal_no })
    payTarget.value = null
    payPspRef.value = ''
    // 令⑧:打款/驳回回传单行快照 ⇒ 行级原位替换;行脱离当前状态筛选面则移除
    patchWithdrawalRow(row)
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    payBusy.value = false
  }
}

const rejectTarget = ref<AdminWithdrawalDto | null>(null)
const rejectReason = ref('')
const rejectBusy = ref(false)

async function submitReject() {
  const target = rejectTarget.value
  const reason = rejectReason.value.trim()
  if (!target || !reason || rejectBusy.value) return
  rejectBusy.value = true
  try {
    const row = await paymentAdminApi.rejectWithdrawal(target.id, reason)
    notifySuccess('payment.withdrawRejectedToast', { no: row.withdrawal_no })
    rejectTarget.value = null
    rejectReason.value = ''
    patchWithdrawalRow(row)
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    rejectBusy.value = false
  }
}

function withdrawalStatusLabel(status: AdminWithdrawalDto['status']): string {
  return t(`payment.withdrawalStatus.${status}` as MessageKey)
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- UNPENTENNIUM D3(令③):补 PageHeader(全控制台唯一裸 Tabs 页;页头同型臂)。
         CHROMIUM_V1 D1(V-003/R2):Tab 身份仍在路径段(V115)⇒ `Tabs` 只承担
         视觉与键盘可达,内容切换仍由路由驱动。 -->
    <PageHeader :title="t('nav.payments')" />
    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap">
        <TabsTrigger
          v-for="tabKey in TABS"
          :key="tabKey"
          :value="tabKey"
          :data-testid="`payment-tab-${tabKey}`"
        >
          {{ t(`payment.tab.${tabKey}` as MessageKey) }}
        </TabsTrigger>
      </TabsList>
    </Tabs>

    <!-- 钱包流水:全站用户资金流水的唯一管理面(平台账户退役)。 -->
    <WalletLedgerPanel v-if="tab === 'wallet'" />

    <!-- 收款参数(WO-153:自商贸页迁入;开关/订单 TTL/额度界/折算率) -->
    <PaymentSettingsCard
      v-if="tab === 'settings'"
      data-testid="payment-settings-section"
    />

    <!-- 支付通道 -->
    <Card v-if="tab === 'providers'">
      <CardHeader>
      </CardHeader>
      <CardContent>
        <div class="mb-3">
          <Button
            size="sm"
            data-testid="payment-provider-create"
            @click="openCreate"
          >
            {{ t('payment.createProvider') }}
          </Button>
        </div>
        <div class="relative">
          <TablePanelSkeleton
            v-if="providersHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="pageSize"
            row-height="two-line"
            :toolbar="false"
            :pager="false"
          />
          <!-- BERKELIUM D8(令⑦):错误与空态分因 —— 失败不得伪装成「暂无」 -->
          <Empty
            v-else-if="providersHandle.phase.value === 'error'"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <StackTable
            v-else-if="(providersHandle.data.value?.length ?? 0) > 0"
            :caption="t('payment.tab.providers')"
          >
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.name.cls" data-col-display="identity">
                  {{ t('payment.colName') }}
                </TableHead>
                <TableHead :class="COL.badge.cls" data-col-display="metric">
                  {{ t('payment.colKind') }}
                </TableHead>
                <TableHead :class="COL.text.cls" data-col-display="mono">
                  {{ t('payment.colBaseUrl') }}
                </TableHead>
                <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">
                  {{ t('payment.colEnabled') }}
                </TableHead>
                <TableHead :class="COL.action.cls" data-col-display="action" />
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow
                v-for="p in providersHandle.data.value"
                :key="p.id"
                data-testid="payment-provider-row"
              >
                <TableCell :class="COL.name.cls">
                  <TruncatedText :text="p.name" />
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <div class="flex flex-col items-start gap-1">
                    <Badge variant="outline">{{ p.kind }}</Badge>
                    <span class="text-xs text-muted-foreground">
                      {{ p.currency }}<template v-if="p.token"> · {{ p.token }}/{{ p.network }}</template>
                    </span>
                  </div>
                </TableCell>
                <TableCell :class="COL.text.cls">
                  <TruncatedText :text="p.api_base_url" />
                </TableCell>
                <TableCell :class="COL.state.cls">
                  <Switch
                    :model-value="p.enabled"
                    :aria-label="t('payment.colEnabled')"
                    @update:model-value="(v: boolean) => toggleProvider(p, v)"
                  />
                </TableCell>
                <!-- YTTERBIUM_V1 D7(业主令⑦):行操作收敛进**菜单按钮**
                     (旧形态 4 枚并列 ghost 图标钮,与同域 ProvidersPage 范式分叉且窄屏拥挤)。
                     destructive 项殿后(同 MENU_ITEM_ORDER 约定)。 -->
                <TableCell :class="COL.action.cls" @click.stop>
                  <DropdownMenu>
                    <DropdownMenuTrigger as-child>
                      <Button
                        data-testid="row-more"
                        variant="ghost"
                        size="icon-sm"
                        :aria-label="t('common.moreActions')"
                      >
                        <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                      </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                      <DropdownMenuItem @click="openEdit(p)">
                        <MorphIcon :icon="Pencil" reducedMotion="user" />
                        {{ t('payment.editAction') }}
                      </DropdownMenuItem>
                      <DropdownMenuItem @click="revealProvider(p)">
                        <MorphIcon :icon="Eye" reducedMotion="user" />
                        {{ t('payment.revealShort') }}
                      </DropdownMenuItem>
                      <DropdownMenuItem @click="probeProvider(p)">
                        <MorphIcon :icon="Activity" reducedMotion="user" />
                        {{ t('payment.probeAction') }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        variant="destructive"
                        @click="deleteProvider(p)"
                      >
                        <MorphIcon :icon="Trash2" reducedMotion="user" />
                        {{ t('payment.deleteAction') }}
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <Empty
            v-else
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="CreditCard" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('payment.emptyProviders') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <LoadingOverlay :active="providersHandle.loadedOnce.value && providersHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- 订单台账 -->
    <Card v-else-if="tab === 'orders'">
      <CardHeader>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <TablePanelSkeleton
            v-if="ordersHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="pageSize"
            row-height="two-line"
            :toolbar="false"
          />
          <Empty
            v-else-if="ordersHandle.phase.value === 'error'"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <template v-else-if="ordersRows.length > 0">
            <StackTable :caption="t('payment.tab.orders')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.datetime.cls" data-col-display="metric" data-col-priority="secondary">
                    {{ t('payment.colCreatedAt') }}
                  </TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="identity">
                    {{ t('payment.colTopupNo') }}
                  </TableHead>
                  <TableHead :class="COL.badge.cls" data-col-display="metric">
                    {{ t('payment.colStatus') }}
                  </TableHead>
                  <TableHead :class="COL.num.cls" data-col-display="metric">
                    {{ t('payment.colAmount') }}
                  </TableHead>
                  <TableHead :class="COL.text.cls" data-col-display="metric" data-col-priority="secondary">
                    {{ t('payment.colFailure') }}
                  </TableHead>
                  <TableHead :class="COL.action.cls" data-col-display="action" />
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow
                  v-for="o in ordersRows"
                  :key="o.id"
                  data-testid="payment-order-row"
                >
                  <TableCell :class="COL.datetime.cls">
                    {{ formatDateTime(o.created_at) }}
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <TruncatedText class="font-mono" :text="o.topup_no" />
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <Badge variant="outline">
                      {{ t(`payment.status.${o.status}` as MessageKey) }}
                    </Badge>
                  </TableCell>
                  <TableCell :class="`${COL.num.cls} font-mono`">
                    {{ formatUsd(o.amount_usd) }}
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <TruncatedText :text="o.failure_code ?? EMPTY_VALUE" />
                  </TableCell>
                  <!-- YTTERBIUM_V1 D7(业主令⑦):订单行操作同收进**菜单按钮**
                       (与通道表同范式 —— 旧形态 3 枚并列 ghost 图标钮,状态
                       相关项按 v-if 隐显;越界判据 F-029「订单台账同款并列钮」) -->
                  <TableCell :class="COL.action.cls" @click.stop>
                    <DropdownMenu>
                      <DropdownMenuTrigger as-child>
                        <Button
                          data-testid="row-more"
                          variant="ghost"
                          size="icon-sm"
                          :aria-label="t('common.moreActions')"
                        >
                          <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuItem
                          v-if="o.status === 'pending' || o.status === 'expired'"
                          @click="reconcileOrder(o)"
                        >
                          <MorphIcon :icon="RefreshCw" reducedMotion="user" class="size-4" />
                          {{ t('payment.reconcileAction') }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          v-if="o.status === 'pending' || o.status === 'expired'"
                          @click="manualTarget = o"
                        >
                          <MorphIcon :icon="FileText" reducedMotion="user" class="size-4" />
                          {{ t('payment.manualAction') }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          v-if="o.status === 'pending'"
                          variant="destructive"
                          @click="cancelOrder(o)"
                        >
                          <MorphIcon :icon="X" reducedMotion="user" class="size-4" />
                          {{ t('payment.cancelAction') }}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              class="mt-4"
              :page="ordersPage"
              :page-size="pageSize"
              :total="ordersTotal"
              @update:page="(p: number) => { ordersPage = p; void ordersHandle.run() }"
              @update:page-size="(s: number) => { pageSize = s; ordersPage = 1; void ordersHandle.run() }"
            />
          </template>
          <Empty
            v-else
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="FileText" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('payment.emptyOrders') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <LoadingOverlay :active="ordersHandle.loadedOnce.value && ordersHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- 提现处理队列(FERRUM_V1 D7) -->
    <Card v-else-if="tab === 'withdrawals'">
      <CardHeader>
      </CardHeader>
      <CardContent>
        <FilterBar class="mb-3">
          <Select
            :model-value="wdStatus"
            @update:model-value="(v: unknown) => (wdStatus = String(v) as typeof wdStatus)"
          >
            <SelectTrigger
              class="w-full sm:w-44"
              data-testid="withdraw-status-filter"
              :aria-label="t('payment.withdrawFilterStatus')"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="requested" class="text-xs">
                {{ t('payment.withdrawalStatus.requested') }}
              </SelectItem>
              <SelectItem value="paid" class="text-xs">
                {{ t('payment.withdrawalStatus.paid') }}
              </SelectItem>
              <SelectItem value="rejected" class="text-xs">
                {{ t('payment.withdrawalStatus.rejected') }}
              </SelectItem>
              <SelectItem value="all" class="text-xs">
                {{ t('common.all') }}
              </SelectItem>
            </SelectContent>
          </Select>
        </FilterBar>
        <div class="relative">
          <TablePanelSkeleton
            v-if="wdHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="pageSize"
            row-height="two-line"
            :toolbar="false"
          />
          <Empty
            v-else-if="wdHandle.phase.value === 'error'"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <template v-else-if="wdRows.length > 0">
            <StackTable :caption="t('payment.tab.withdrawals')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.datetime.cls" data-col-display="metric" data-col-priority="secondary">
                    {{ t('payment.colCreatedAt') }}
                  </TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="identity">
                    {{ t('payment.withdrawNo') }}
                  </TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="metric">
                    {{ t('payment.withdrawUser') }}
                  </TableHead>
                  <TableHead :class="COL.badge.cls" data-col-display="metric">
                    {{ t('payment.colStatus') }}
                  </TableHead>
                  <TableHead :class="COL.num.cls" data-col-display="metric">
                    {{ t('payment.colAmount') }}
                  </TableHead>
                  <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">
                    {{ t('payment.withdrawDecision') }}
                  </TableHead>
                  <TableHead :class="COL.action.cls" data-col-display="action" />
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow
                  v-for="w in wdRows"
                  :key="w.id"
                  data-testid="withdraw-row"
                >
                  <TableCell :class="COL.datetime.cls">
                    {{ formatEpochSeconds(w.requested_at) }}
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <TruncatedText class="font-mono text-xs" :text="w.withdrawal_no" />
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <TruncatedText class="font-mono text-xs" :text="w.user_id" />
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <Badge
                      :variant="w.status === 'paid' ? 'default' : w.status === 'rejected' ? 'destructive' : 'secondary'"
                    >
                      {{ withdrawalStatusLabel(w.status) }}
                    </Badge>
                  </TableCell>
                  <TableCell :class="`${COL.num.cls} font-mono`">
                    {{ formatUsd(w.amount) }}
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <TruncatedText
                      v-if="w.status === 'rejected' && w.failure_reason"
                      class="text-warning-foreground"
                      :text="w.failure_reason"
                    />
                    <TruncatedText
                      v-else-if="w.status === 'paid' && w.psp_ref"
                      class="text-muted-foreground"
                      :text="w.psp_ref"
                    />
                    <span v-else class="text-muted-foreground">{{ EMPTY_VALUE }}</span>
                  </TableCell>
                  <TableCell :class="COL.action.cls" @click.stop>
                    <DropdownMenu>
                      <DropdownMenuTrigger as-child>
                        <Button
                          data-testid="row-more"
                          variant="ghost"
                          size="icon-sm"
                          :aria-label="t('common.moreActions')"
                        >
                          <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuItem
                          v-if="w.status === 'requested'"
                          @click="payTarget = w; payPspRef = ''"
                        >
                          <MorphIcon :icon="Banknote" reducedMotion="user" class="size-4" />
                          {{ t('payment.withdrawPayAction') }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          v-if="w.status === 'requested'"
                          variant="destructive"
                          @click="rejectTarget = w; rejectReason = ''"
                        >
                          <MorphIcon :icon="Ban" reducedMotion="user" class="size-4" />
                          {{ t('payment.withdrawRejectAction') }}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              class="mt-4"
              :page="wdPage"
              :page-size="pageSize"
              :total="wdTotal"
              @update:page="(p: number) => { wdPage = p; void wdHandle.run() }"
              @update:page-size="(s: number) => { pageSize = s; wdPage = 1; void wdHandle.run() }"
            />
          </template>
          <Empty
            v-else
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="Banknote" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('payment.emptyWithdrawals') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <LoadingOverlay :active="wdHandle.loadedOnce.value && wdHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- 通知尝试 -->
    <Card v-else-if="tab === 'attempts'">
      <CardHeader>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <TablePanelSkeleton
            v-if="attemptsHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="pageSize"
            row-height="two-line"
            :toolbar="false"
          />
          <Empty
            v-else-if="attemptsHandle.phase.value === 'error'"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <template v-else-if="attemptsRows.length > 0">
            <StackTable :caption="t('payment.tab.attempts')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.datetime.cls" data-col-display="metric">
                    {{ t('payment.colCreatedAt') }}
                  </TableHead>
                  <TableHead :class="COL.badge.cls" data-col-display="metric">
                    {{ t('payment.colOutcome') }}
                  </TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="identity">
                    {{ t('payment.colTopupNo') }}
                  </TableHead>
                  <TableHead :class="COL.text.cls" data-col-display="metric">
                    {{ t('payment.colSourceIp') }}
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow
                  v-for="a in attemptsRows"
                  :key="a.id"
                  data-testid="payment-attempt-row"
                >
                  <TableCell :class="COL.datetime.cls">
                    {{ formatDateTime(a.created_at) }}
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <!-- **ZINC_V1 D1(v3.1)连带**：`outcome` 是机器码（`rejected_amount` /
                         `rejected_signature` 实测 18 字符 ≈ 110px+徽标内距 > 档上界 112px
                         的内容盒 96px）—— v3 的 δ 兜底撤掉后必须由本格自带截断载体
                         （e2e `m01 [iii]/[iv]` @1280 实测越界 +18/+28px 与邻格相交）。 -->
                    <AppTooltip :label="a.outcome">
                      <Badge variant="outline" class="max-w-full">
                        <span class="min-w-0 truncate">{{ a.outcome }}</span>
                      </Badge>
                    </AppTooltip>
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <TruncatedText class="font-mono" :text="a.topup_no ?? EMPTY_VALUE" />
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <TruncatedText :text="a.source_ip ?? EMPTY_VALUE" />
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              class="mt-4"
              :page="attemptsPage"
              :page-size="pageSize"
              :total="attemptsTotal"
              @update:page="(p: number) => { attemptsPage = p; void attemptsHandle.run() }"
              @update:page-size="(s: number) => { pageSize = s; attemptsPage = 1; void attemptsHandle.run() }"
            />
          </template>
          <Empty
            v-else
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="FileText" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('payment.emptyAttempts') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <LoadingOverlay :active="attemptsHandle.loadedOnce.value && attemptsHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- 通道创建/编辑(一表单双模,V66;secret 留空 = 保留原密文) -->
    <Dialog
      :open="dialogOpen"
      @update:open="(v: boolean) => { dialogOpen = v }"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ editId === null ? t('payment.createProvider') : t('payment.editProvider') }}</DialogTitle>
        </DialogHeader>
        <!-- CHROMIUM_V1 D1/V-001:手搓行容器 + 裸标签退役,改官方 Field 族;
             表单体收进 <form> + type=submit ⇒ Enter 提交与提交态(Spinner)同一处管。 -->
        <form
          id="payment-provider-form"
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitProvider"
        >
          <Field>
            <FieldLabel for="payment-kind">{{ t('payment.colKind') }}</FieldLabel>
            <Select
              v-model="form.kind"
              :disabled="editId !== null"
            >
              <SelectTrigger id="payment-kind">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="k in KINDS"
                  :key="k"
                  :value="k"
                >
                  {{ k }}
                </SelectItem>
              </SelectContent>
            </Select>
          </Field>
          <!-- 协议名按 wire 标识直出(LUMEN D4 ②:另造一份显示名词表 = 第二套事实源) -->
          <Field>
            <FieldLabel for="payment-name">{{ t('payment.colName') }}</FieldLabel>
            <Input
              id="payment-name"
              v-model="form.name"
              autocomplete="off"
            />
          </Field>
          <Field>
            <FieldLabel for="payment-base">{{ t('payment.colBaseUrl') }}</FieldLabel>
            <Input
              id="payment-base"
              v-model="form.api_base_url"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
          <Field>
            <FieldLabel for="payment-pid">{{ t('payment.colPid') }}</FieldLabel>
            <Input
              id="payment-pid"
              v-model="form.pid"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
          <!-- 应用身份位(微信 appid / 支付宝 app_id;键名由 KIND_SPEC 给,模板零拼串) -->
          <Field
            v-if="kindSpec.paramsKey"
          >
            <FieldLabel for="payment-app-id">{{ t('payment.colAppId') }}</FieldLabel>
            <Input
              id="payment-app-id"
              v-model="form.app_id"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
          <Field
            v-if="kindSpec.serialNo"
          >
            <FieldLabel for="payment-serial-no">{{ t('payment.colSerialNo') }}</FieldLabel>
            <Input
              id="payment-serial-no"
              v-model="form.serial_no"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
          <Field>
            <FieldLabel for="payment-secret">{{ t(kindSpec.secretLabelKey) }}</FieldLabel>
            <PasswordInput
              id="payment-secret"
              v-model="form.secret"
              autocomplete="new-password"
              :placeholder="editId !== null ? t('payment.secretKeep') : undefined"
              @input="onSecretInput"
            />
            <p v-if="editId !== null && revealPendingId === editId" class="text-xs text-muted-foreground">
              {{ t('common.loading') }}
            </p>
            <p v-else-if="revealFailed" class="text-xs text-destructive">
              {{ t('status.error') }}
            </p>
          </Field>
          <!-- 出站签名私钥(仅微信/支付宝):编辑态已由 reveal 回填；回读失败禁保存 -->
          <Field
            v-if="kindSpec.privateKey"
          >
            <FieldLabel for="payment-private-key">{{ t('payment.colPrivateKey') }}</FieldLabel>
            <SecretTextarea
              id="payment-private-key"
              v-model="form.private_key"
              autocomplete="off"
              :rows="4"
              input-class="font-mono"
              :default-visible="editId !== null"
              :placeholder="editId !== null ? t('payment.secretKeep') : undefined"
            />
          </Field>
          <!-- 收款资产与币种（UNHEXTRIUM W5）：成对指定；空 = PSP 自选/占位单 -->
          <Field
            v-if="kindSpec.chain"
          >
            <FieldLabel for="payment-currency">{{ t('payment.colCurrency') }}</FieldLabel>
            <Select
              :model-value="form.currency"
              @update:model-value="(v: unknown) => (form.currency = String(v))"
            >
              <SelectTrigger id="payment-currency" class="w-40">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="usd">USD</SelectItem>
                <SelectItem value="cny">CNY</SelectItem>
              </SelectContent>
            </Select>
          </Field>
          <Field
            v-if="kindSpec.chain"
          >
            <FieldLabel for="payment-token">{{ t('payment.colToken') }}</FieldLabel>
            <Input
              id="payment-token"
              v-model="form.token"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
          <Field
            v-if="kindSpec.chain"
          >
            <FieldLabel for="payment-network">{{ t('payment.colNetwork') }}</FieldLabel>
            <Input
              id="payment-network"
              v-model="form.network"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
          <Field>
            <FieldLabel for="payment-cidrs">{{ t('payment.colCidrs') }}</FieldLabel>
            <Input
              id="payment-cidrs"
              v-model="form.notify_allow_cidrs"
              autocomplete="off"
              class="font-mono"
            />
          </Field>
        </form>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            @click="dialogOpen = false"
          >
            {{ t('common.cancel') }}
          </Button>
          <LoadingButton
            type="submit"
            form="payment-provider-form"
            data-testid="payment-provider-submit"
            :loading="formBusy"
            :disabled="formInvalid"
            @click="submitProvider"
          >
            {{ t('common.save') }}
          </LoadingButton>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 手工补单(force 在后端强制;金额不可输入 = 结构性防伪造,AC-19) -->
    <Dialog
      :open="manualTarget !== null"
      @update:open="(v: boolean) => { if (!v) manualTarget = null }"
    >
      <DialogContent :class="DIALOG_WIDTH.sm">
        <DialogHeader>
          <DialogTitle>{{ t('payment.manualTitle') }}</DialogTitle>
        </DialogHeader>
        <!-- 人民币单要对着 PSP 那侧的数核(V33 域内全集);两枚数一律服务端给,零换算 -->
        <p
          v-if="manualTarget && manualTarget.currency !== 'usd'"
          class="text-sm text-muted-foreground"
        >
        </p>
          <Field>
          <FieldLabel for="payment-manual-trade">{{ t('payment.colTradeNo') }}</FieldLabel>
          <Input
            id="payment-manual-trade"
            v-model="manualTradeNo"
            autocomplete="off"
            class="font-mono"
          />
          </Field>
        <DialogFooter>
          <Button
            variant="outline"
            @click="manualTarget = null"
          >
            {{ t('common.cancel') }}
          </Button>
          <Button
            data-testid="payment-manual-submit"
            :disabled="manualBusy || !manualTradeNo.trim()"
            @click="submitManual"
          >
            {{ t('payment.manualConfirm') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 提现打款(FERRUM_V1 D7):psp_ref 可选(线下回单号),≤128 由后端校验 -->
    <Dialog
      :open="payTarget !== null"
      @update:open="(v: boolean) => { if (!v) payTarget = null }"
    >
      <DialogContent :class="DIALOG_WIDTH.sm">
        <DialogHeader>
          <DialogTitle>{{ t('payment.withdrawPayTitle') }}</DialogTitle>
          <DialogDescription>
          </DialogDescription>
        </DialogHeader>
        <form
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitPayout"
        >
          <Field>
            <FieldLabel for="withdraw-psp-ref">{{ t('payment.withdrawPspRef') }}</FieldLabel>
            <Input
              id="withdraw-psp-ref"
              v-model="payPspRef"
              autocomplete="off"
              maxlength="128"
              class="font-mono"
              :placeholder="t('payment.withdrawPspRefPlaceholder')"
            />
          </Field>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              @click="payTarget = null"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              data-testid="withdraw-pay-submit"
              :disabled="payBusy"
            >
              {{ t('payment.withdrawPayAction') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- 提现驳回(FERRUM_V1 D7):原因 1..=256,回显给用户 -->
    <Dialog
      :open="rejectTarget !== null"
      @update:open="(v: boolean) => { if (!v) rejectTarget = null }"
    >
      <DialogContent :class="DIALOG_WIDTH.sm">
        <DialogHeader>
          <DialogTitle>{{ t('payment.withdrawRejectTitle') }}</DialogTitle>
          <DialogDescription>
          </DialogDescription>
        </DialogHeader>
        <form
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitReject"
        >
          <Field>
            <FieldLabel for="withdraw-reject-reason">{{ t('payment.withdrawRejectReason') }}</FieldLabel>
            <Textarea
              id="withdraw-reject-reason"
              v-model="rejectReason"
              rows="3"
              maxlength="256"
              :placeholder="t('payment.withdrawRejectReasonPlaceholder')"
            />
          </Field>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              @click="rejectTarget = null"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              variant="destructive"
              data-testid="withdraw-reject-submit"
              :disabled="rejectBusy || !rejectReason.trim()"
            >
              {{ t('payment.withdrawRejectAction') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
