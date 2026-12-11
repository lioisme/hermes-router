<script setup lang="ts">
import { SEARCH_DEBOUNCE_MS } from '@/lib/list'
import { useTimeoutFn } from '@vueuse/core'
import { ChartColumn, CircleUserRound, EllipsisVertical, FlaskConical, Inbox, KeyRound, Pencil, ShieldCheck, ShieldOff, Trash2, TriangleAlert, UserPlus, Wallet, ArrowDown, ArrowUp, ChevronsUpDown } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { fieldErrors, mergeToggleSnapshot, batchApi, usersApi, mailApi, oauthProvidersApi } from '@/api'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { formatSignedUsd, walletKindVisual } from '@/lib/domain/walletKind'
import { needsBackpage } from '@/lib/list'
import type { AdminUserRow, BatchOp, BatchResult, WalletTransactionDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { useZodForm } from '@/composables/useZodForm'
import { identityFieldErrors, passwordSchema, adminCreateUserSchema } from '@/forms/schemas'
import { t } from '@/locales'
import { EMPTY_VALUE, amountToneOf, formatDateTime } from '@/lib/format'
import { DIALOG_WIDTH } from '@/lib/dialog'
// AURUM_V1:金额格式化单源 formatUsd(R11 禁美分轨道)
import { formatUsd, parseUsdInput } from '@/lib/money'
import { newIdempotencyKey } from '@/lib/idempotency'
import { roleBadge } from '@/lib/status'
import { userProfilePath } from '@/lib/userNav'
import { useSessionStore } from '@/stores/session'
import { LoadingOverlay, MobileCard, MobileCardField, MobileCardList } from '@/lib/components'
import { KvRow } from '@/lib/components'
import { EmailVerificationBadge } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { AppTooltip } from '@/lib/components'
import { COL } from '@/lib/columns'
import { PasswordInput } from '@/lib/components'
import { PagerBar, FilterBar, SearchInput } from '@/lib/components'
import { BatchToolbar } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Checkbox } from '@/components/ui/checkbox'
import { BatchRowCheckbox } from '@/lib/components'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { StackTable } from '@/lib/components'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { useUiStore } from '@/stores/ui'
import { usePublicConfigStore } from '@/stores/public-config'
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'

const page = ref(1)
const ui = useUiStore()
const config = usePublicConfigStore()
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const query = ref('')
// 业主令⑮:用户名/余额排序(默认 username asc);点击表头循环 asc→desc→asc
const sortBy = ref<'username' | 'balance'>('username')
const sortOrder = ref<'asc' | 'desc'>('asc')
// 服务端读参数快照:搜索/过滤防抖后写入,与排序一起构成 queryKey(避免逐键请求)
const appliedQuery = ref<string>()
const appliedOauth = ref<string>()
const appliedStatus = ref<string>()
const appliedEmailDomain = ref<string>()
// UNTRISEPTIUM_V1 令③:按第三方绑定平台筛选(绑定账号独立列表页退役,收敛到本列表;
// 选项源 = 管理端全量平台(WO-162 令④:含停用平台,历史绑定可筛),`all` = 不过滤)
const oauthFilter = ref('all')
const adminOauthOptions = ref<{ id: string, label: string }[]>([])
const oauthProviderOptions = computed(() =>
  adminOauthOptions.value.length
    ? adminOauthOptions.value
    : config.oauthProviders.map(p => ({ id: p.id, label: config.oauthProviderLabel(p.id) })),
)
// WO-162 令④:邮箱筛选 = **识别条目**(规则 name + 展示名)+ `other`;
// 选项源 = 识别分布数据的 provider 聚合(与识别管理同源),不再用原始域名。
const statusFilter = ref('all')
const emailDomainFilter = ref('all')
const emailDomainOptions = ref<{ value: string, label: string }[]>([])
onMounted(async () => {
  try {
    const stats = await mailApi.emailDomainStats()
    const opts = stats.providers
      .filter(p => p.provider && p.provider !== 'other')
      .map(p => ({ value: p.provider, label: p.label || p.provider }))
    emailDomainOptions.value = [...opts, { value: 'other', label: t('users.emailDomainFilterOther') }]
  } catch { /* 分布数据不可达 = 筛选项缺省,列表照常 */ }
  try {
    const providers = await oauthProvidersApi.oauthProviders()
    adminOauthOptions.value = providers.map(p => ({ id: p.provider, label: config.oauthProviderLabel(p.provider) }))
  } catch { /* 管理端平台列表不可达 = 回落公共配置(仅启用平台) */ }
})
// G-1 已落地:搜索走服务端 ?q= 参数(username/email 模糊匹配)
// 业主令⑮:queryKey 含排序 + 页码 + 已应用过滤,键变即重取(排序即时生效)
const usersHandle = useAsyncData(signal =>
  usersApi.users(
    page.value,
    pageSize.value,
    appliedQuery.value,
    appliedOauth.value,
    appliedStatus.value,
    appliedEmailDomain.value,
    sortBy.value,
    sortOrder.value,
    signal,
  ),
  {
    arrayKey: 'users',
    queryKey: ['admin-users', page, pageSize, appliedQuery, appliedOauth, appliedStatus, appliedEmailDomain, sortBy, sortOrder],
  },
)

const rows = computed(() => usersHandle.data.value?.users ?? [])
const total = computed(() => usersHandle.data.value?.total ?? 0)

/** 表头排序:切换列 = 升序起步;同列再点 = asc↔desc。 */
function toggleSort(column: 'username' | 'balance') {
  if (sortBy.value !== column) {
    sortBy.value = column
    sortOrder.value = 'asc'
  }
  else {
    sortOrder.value = sortOrder.value === 'asc' ? 'desc' : 'asc'
  }
  page.value = 1
}

function ariaSort(column: 'username' | 'balance'): 'ascending' | 'descending' | 'none' {
  if (sortBy.value !== column) return 'none'
  return sortOrder.value === 'asc' ? 'ascending' : 'descending'
}

function sortIcon(column: 'username' | 'balance') {
  if (sortBy.value !== column) return ChevronsUpDown
  return sortOrder.value === 'asc' ? ArrowUp : ArrowDown
}

// ORBIT_V1 D12/D4:防护矩阵镜像 —— 开关与删除仅对「自己 + 初始管理员」禁用/隐藏
const session = useSessionStore()
// GRANITE_V1 D8:查看用量深链
const router = useRouter()

/**
 * APEX_V1 D2(要求②):行点击 → 用户信息页。集中式交互守卫 —— 开关/勾选框/
 * 行菜单/深链按钮等控件点击不冒泡为导航(「点开关跳页面」防护,无需逐控件 stop)。
 */
function goProfile(row: AdminUserRow, e: MouseEvent) {
  const target = e.target as HTMLElement | null
  if (target?.closest('button,a,input,label,select,[role="switch"],[role="checkbox"],[role="menuitem"],[role="menu"],[data-no-row-nav]'))
    return
  void router.push(userProfilePath(row.user))
}
const meId = computed(() => session.me?.user.id ?? null)
function isSelf(row: AdminUserRow): boolean {
  return meId.value !== null && row.user.id === meId.value
}
function isLocked(row: AdminUserRow): boolean {
  return isSelf(row) || row.user.is_initial_admin
}

// ---- 批量管理(PORTAL_V2 §5.4;ORBIT_V1 D5:batch delete = 物理删除)----
// ZENITH D10:锁定行(自我 ‖ 初始管理员)不可被框选 —— 勾选/全选/全选态
// 全部以可选集为准,批量提交前防御性再过滤(防选择态陈旧)。
const batch = useBatchSelection(
  () => rows.value.map(r => r.user.id as number | string),
  () => rows.value.filter(r => !isLocked(r)).map(r => r.user.id as number | string),
)
const batchBusy = ref(false)

async function runBatch(op: BatchOp) {
  // 防御性过滤:仅提交可选集内的 id(选择态与数据短暂错位时兜底)
  const selectable = new Set<string | number>(
    rows.value.filter(r => !isLocked(r)).map(r => r.user.id),
  )
  const ids = [...batch.selected.value].filter(id => selectable.has(id))
  if (ids.length === 0) return
  const ok = await ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r: BatchResult = await batchApi.batch('users', ids, op)
    notifyBatchResult(r)
    for (const item of r.results.filter(x => !x.ok)) {
      notifyErrorText(batchErrorLabel(item.id, item.error))
    }
    // ZENITH D1:批量逐项行级更新(成功项 patch/remove,零整表重取)
    for (const item of r.results.filter(x => x.ok)) {
      if (op === 'delete') {
        usersHandle.removeItem<AdminUserRow>(row => row.user.id === item.id)
      }
      else {
        usersHandle.patchItem<AdminUserRow>(
          row => row.user.id === item.id,
          row => ({ ...row, user: { ...row.user, is_active: op === 'enable' } }),
        )
      }
    }
    batch.clear()
    batch.syncVisible()
    // PINNACLE_V1 D5·V3:批量删空当前页统一回退(导航语义)
    if (op === 'delete' && needsBackpage(rows.value.length, page.value)) {
      page.value -= 1
    }
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

// ---- 行级启停(PORTAL_V2 §5.5)----
const statusBusy = ref<number | string | null>(null)

/** COBALT_V1 D14(V355):测试人员开关(行级快照就地更新,与启停同范式)。 */
const testerBusy = ref<string | null>(null)

async function setUserTester(row: AdminUserRow, isTester: boolean) {
  testerBusy.value = row.user.id
  try {
    const r = await usersApi.updateUser(row.user.id, { is_tester: isTester })
    await usersHandle.applySnapshot<AdminUserRow>(
      item => item.user.id === row.user.id,
      item => ({ ...item, user: { ...r.user, is_tester: isTester } }),
    )
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    testerBusy.value = null
  }
}

async function setUserStatus(row: AdminUserRow, active: boolean) {
  // ORBIT_V1 D6 镜像:自我 + 初始管理员双守卫(其余管理员可被停用)
  if (isLocked(row)) return
  statusBusy.value = row.user.id
  try {
    // PINNACLE_V1 D6·F4:停用不前置确认(可逆;删除/吊销会话保留确认)
    // NEXUS_V1 D1:嵌套 user 快照 + Switch 字段以请求意图为准
    const r = await usersApi.setUserStatus(row.user.id, active)
    const nextUser = mergeToggleSnapshot(r.user, 'is_active', active)
    await usersHandle.applySnapshot<AdminUserRow>(
      item => item.user.id === row.user.id,
      item => ({ ...item, user: nextUser }),
    )
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    // ORBIT_V1 D12:失败 toast(与全站写操作反馈范式一致)
    notifyError(e)
  }
  finally {
    statusBusy.value = null
  }
}

// ---- 删除用户(ORBIT_V1 D5/D12:物理删除 + 行级移除)----
const deleteBusy = ref<string | null>(null)

async function deleteUser(row: AdminUserRow) {
  const ok = await ask({
    title: t('users.deleteConfirmTitle', { name: row.user.username }),
    body: t('users.deleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  deleteBusy.value = row.user.id
  try {
    await usersApi.deleteUser(row.user.id)
    usersHandle.removeItem<AdminUserRow>(item => item.user.id === row.user.id)
    notifySuccess('users.deleteSuccess')
    // SPECTRUM D5 exempt:当前页删空且非首页 → 回退一页(导航语义,避免空页)
    if (rows.value.length === 0 && page.value > 1) {
      page.value -= 1
    }
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    deleteBusy.value = null
  }
}

// 搜索防抖:输入稳定 300ms 后写回服务端参数快照并回到第 1 页
// (queryKey 含快照 ⇒ 键变即重取,零逐键请求)
// HS-08:防抖改 useTimeoutFn(随作用域自动停表;旧形态离开页面还会打一次请求)
const searchDebounce = useTimeoutFn(() => {
  appliedQuery.value = query.value.trim() || undefined
  appliedOauth.value = oauthFilter.value !== 'all' ? oauthFilter.value : undefined
  appliedStatus.value = statusFilter.value !== 'all' ? statusFilter.value : undefined
  appliedEmailDomain.value = emailDomainFilter.value !== 'all' ? emailDomainFilter.value : undefined
  page.value = 1
}, SEARCH_DEBOUNCE_MS, { immediate: false })
watch([query, oauthFilter, statusFilter, emailDomainFilter], () => searchDebounce.start())

watch(pageSize, () => {
  page.value = 1
})

// ORION_V1 D12:翻页/搜索/筛选/排序/页宽变化后清理失效选中(对齐 PlansAdminPage/RedeemCodesPage
// 范式;BatchToolbar 计数不再包含不可见 id,提交侧再过滤仍兜底)
watch([page, pageSize, query, oauthFilter, statusFilter, emailDomainFilter, sortBy, sortOrder], () => {
  batch.syncVisible()
})

// ---- 钱包 Dialog(AURUM_V1 D6/D7;列表不加余额列,行级余额经对话框拉取)----
const walletDialogOpen = ref(false)
const walletTarget = ref<AdminUserRow | null>(null)
// 调整表单:金额输入保留原始字符串(带符号 USD),提交前经 parseUsdInput 解析
const walletAmountInput = ref('')
const walletMemo = ref('')
const walletAdjustSubmitting = ref(false)
/**
 * STACK_V1 SD-05:一次「调整意图」一枚幂等键 —— 对话框开时铸造、成功落地后作废,
 * **失败(含 30s 超时)保留**:客户端分不出「未落库」与「已落库但回包丢了」,
 * 同键重试由服务端「预留 + 完成同事务」保证要么回放首次响应、要么重执行(预留已随回滚消失)。
 * 改金额后再按保存 ⇒ 同键异指纹 ⇒ 409 idempotency_key_conflict(该情形无安全自动答案)。
 */
let walletIdemKey = ''
// 流水分页(时间倒序由服务端保证)
// STACK_V1 ST-05:旧形态是手搓四件套(loading/loadedOnce/tx/total + 无 seq 守卫、
// 无 AbortController)⇒ 连点翻页可后发先至覆盖。改吃 useAsyncData(竞态与吐司单源)。
const walletTxPage = ref(1)
const walletTxPageSize = ref(10)
const walletHandle = useAsyncData(
  signal => usersApi.userWallet(walletTarget.value!.user.id, walletTxPage.value, walletTxPageSize.value, signal),
  { immediate: false, arrayKey: 'transactions' },
)
// WO-127 批2(令③):页宽变更 = 归 1 + 重取(载荷经 v-model:page-size 写回,
// 箭头字面量接线已被宪审 CT-13b 禁入 —— 重取一律方法引用)
function onWalletTxPageSize() {
  walletTxPage.value = 1
  void walletHandle.run()
}
const walletTx = computed(() => walletHandle.data.value?.transactions ?? [])
const walletTotal = computed(() => walletHandle.data.value?.total ?? 0)
const walletBalance = computed(() => walletHandle.data.value?.balance ?? null)

function openWallet(row: AdminUserRow) {
  walletTarget.value = row
  walletAmountInput.value = ''
  walletMemo.value = ''
  walletIdemKey = newIdempotencyKey()
  // 上一位用户的流水不得残留在本轮骨架前(旧形态靠手写清空,现清句柄数据)
  walletHandle.data.value = null
  walletTxPage.value = 1
  walletDialogOpen.value = true
  void walletHandle.run()
}

async function submitAdjust() {
  if (!walletTarget.value) return
  const amount = parseUsdInput(walletAmountInput.value)
  // 带符号非零金额本地拦截;透支(insufficient_balance)由服务端 fail-closed 裁决
  if (amount === undefined || amount === 0) {
    notifyErrorText(t('aurum.wallet.invalidAmount'))
    return
  }
  walletAdjustSubmitting.value = true
  try {
    const r = await usersApi.adjustWallet(walletTarget.value.user.id, amount, walletMemo.value.trim(), walletIdemKey)
    // ZENITH D1:响应快照原位更新 —— 余额就地替换,流水行头部插入(零重取)
    // 响应快照原位更新:余额与流水头插同一状态源(句柄 data),禁另开第二份 ref
    // POLONIUM_V1 D2(NE-11):**禁非空断言** —— 首屏未回包时 `data` 为 null,
    // 旧写法 `data.value!.transactions` 会抛 TypeError 并被渲染成「网络异常」。
    const snapshot = walletHandle.data.value
    if (!snapshot) {
      // 快照未就绪 ⇒ 退化为重取(而不是在本地拼一个不存在的旧值)
      await walletHandle.run()
      notifySuccess('aurum.wallet.adjustSuccess')
    }
    else {
      walletHandle.data.value = {
        ...snapshot,
        balance: r.balance,
        transactions: [r.transaction, ...snapshot.transactions],
        total: snapshot.total + 1,
      }
      notifySuccess('aurum.wallet.adjustSuccess')
    }
    walletAmountInput.value = ''
    walletMemo.value = ''
    // 本轮意图已落地:下一次调整是**另一笔**操作,换键(同键重放会被后端回放旧响应)
    walletIdemKey = newIdempotencyKey()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    walletAdjustSubmitting.value = false
  }
}

/**
 * 流水类型 → 徽标。呈现单源 = `@/lib/walletKind`(穷尽映射,缺枚举值即编译错),
 * 本处只做「键 → 文案」的翻译。旧实现是三值 switch 且无 default ⇒ 含 `usage` 行时
 * 返回 `undefined`,`:1425` 取 `.variant` 抛 TypeError,钱包对话框整块渲染失败并被
 * 全局 errorHandler 渲染成「网络异常,请稍后重试」(POLONIUM_V1 D2 / 审计 NE-03)。
 */
function kindBadge(kind: WalletTransactionDto['kind']): { label: string, variant: 'default' | 'secondary' | 'outline' } {
  const v = walletKindVisual(kind)
  return { label: t(v.labelKey), variant: v.variant }
}

/** 金额带符号展示:性质方向单源 walletKind.amountPrefix(URANIUM D6 令⑦;
 * 支出族含零恒「-」,禁按金额正负判性质) */
function amountText(kind: WalletTransactionDto['kind'], amount: number): string {
  return formatSignedUsd(kind, amount)
}


const { ask } = useConfirm()


// ---- 重置密码 Dialog ----
const pwdDialogOpen = ref(false)
const pwdTarget = ref<AdminUserRow | null>(null)
const pwdForm = useZodForm(passwordSchema)
const pwdSubmitting = ref(false)

function openResetPassword(row: AdminUserRow) {
  pwdTarget.value = row
  pwdForm.reset()
  pwdDialogOpen.value = true
}

async function submitPassword() {
  if (!pwdTarget.value) return
  const result = pwdForm.validate()
  if (!result.ok) return
  pwdSubmitting.value = true
  try {
    await usersApi.resetPassword(pwdTarget.value.user.id, pwdForm.values.password ?? '')
    notifySuccess('users.resetSuccess')
    // ZENITH D1:重置密码无行数据变化(仅服务端 token_version 递增),无需重取
    pwdDialogOpen.value = false
  }
  catch (e) {
    notifyError(e)
    // STACK_V1 FM-12:新密码不合规等码落到字段位(吐司说发生了什么)
    pwdForm.setErrors(fieldErrors(e, identityFieldErrors()))
  }
  finally {
    pwdSubmitting.value = false
  }
}

// ---- 编辑资料(RECTIFY_V3 D1/G-V1c:username/email;回显原值) ----
const profileDialogOpen = ref(false)
const profileSubmitting = ref(false)
const profileTarget = ref<AdminUserRow | null>(null)
const profileUsername = ref('')
const profileEmail = ref('')

function openProfile(row: AdminUserRow) {
  profileTarget.value = row
  profileUsername.value = row.user.username
  // ATLAS_V1 D4:未绑定邮箱回显空串;提交时按是否输入决定改绑/解绑
  profileEmail.value = row.user.email ?? ''
  profileDialogOpen.value = true
}

async function submitProfile() {
  if (!profileTarget.value) return
  const username = profileUsername.value.trim()
  const email = profileEmail.value.trim()
  if (!username) return
  profileSubmitting.value = true
  try {
    // ATLAS_V1 D4:显式 null = 解绑邮箱 / 值 = 改绑;快照回传 → 行级就地更新
    const r = await usersApi.updateUser(
      profileTarget.value.user.id,
      { username, email: email === null ? undefined : email || null },
    )
    usersHandle.patchItem<AdminUserRow>(item => item.user.id === profileTarget.value!.user.id, item => ({ ...item, user: r.user }))
    notifySuccess('users.profileUpdated')
    profileDialogOpen.value = false
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    profileSubmitting.value = false
  }
}

// ---- 创建用户(ATLAS_V1 D7)----
const createOpen = ref(false)
const createSubmitting = ref(false)
const createForm = useZodForm(adminCreateUserSchema)
const createEmailVerified = ref(true)
// YTTERBIUM_V1 D2(业主令②):管理员旗标入口删除 —— 「设为管理员」开关曾是
// 除首注册用户外唯一的 HTTP 造管理员路径;后端 AdminCreateUserRequest 的
// `is_admin` 字段同批删除(携带按 serde 缺省忽略)。
const createIsTester = ref(false)

function openCreateUser() {
  createForm.reset()
  createEmailVerified.value = true
  createIsTester.value = false
  createOpen.value = true
}

async function submitCreateUser() {
  const result = createForm.validate()
  if (!result.ok) return
  createSubmitting.value = true
  try {
    const email = (createForm.values.email ?? '').trim()
    const r = await usersApi.createUser({
      username: createForm.values.username ?? '',
      password: createForm.values.password ?? '',
      // 空串 = 不绑定邮箱(字段缺席)
      ...(email ? { email, email_verified: createEmailVerified.value } : {}),
      ...(createIsTester.value ? { is_tester: true } : {}),
    })
    // PINNACLE_V1 D5·V8:服务端序 = R8 username 名称序 —— 按名重插(prepend 破序已修);
    // 行根无 id(id 在 row.user),本地同口径定序(名称 NOCASE + id 决胜)。
    const newRow: AdminUserRow = { user: r.user, token_version: 0 }
    const pageData = usersHandle.data.value
    if (pageData) {
      const all = [...pageData.users.filter(x => x.user.id !== newRow.user.id), newRow]
        .sort((a, b) => {
          const an = a.user.username.toLowerCase()
          const bn = b.user.username.toLowerCase()
          if (an !== bn)
            return an < bn ? -1 : 1
          return a.user.id < b.user.id ? -1 : 1
        })
      usersHandle.data.value = { ...pageData, users: all, total: pageData.total + 1 }
    }
    notifySuccess('users.createSuccess')
    createOpen.value = false
  }
  catch (e) {
    notifyError(e)
    createForm.setErrors(fieldErrors(e, identityFieldErrors()))
  }
  finally {
    createSubmitting.value = false
  }
}

async function revokeSessions(row: AdminUserRow) {
  const ok = await ask({
    title: t('users.revokeConfirmTitle', { name: row.user.username }),
    body: t('users.revokeConfirmBody'),
    confirmText: t('users.revokeSessionsAction'),
    destructive: true,
  })
  if (!ok) return
  try {
    const r = await usersApi.revokeSessions(row.user.id)
    notifySuccess('users.revokeSuccess')
    // SUMMIT_V1 D3(业主要求③):响应附新 token_version → 行级快照就地更新
    // (旧「行内 vN 待翻页/刷新对齐」缺口根除)
    usersHandle.patchItem<AdminUserRow>(
      item => item.user.id === row.user.id,
      item => ({ ...item, token_version: r.token_version }),
    )
  }
  catch (e) {
    notifyError(e)
  }
}

function roleOf(row: AdminUserRow) {
  return roleBadge(row.user.is_admin)
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- RUBIDIUM_V1 D1:页题由宿主页(用户管理)承载,本组件只出列表 -->

    <Card>
      <!-- UNHEXBIUM W1(令①):筛选行唯一容器 = FilterBar(旧形态 CardHeader 单 CardAction 全包) -->
      <CardContent class="flex flex-col gap-4 pt-6">
        <FilterBar>
          <!-- UNTRISEPTIUM_V1 令③:按第三方绑定平台筛选(如 GitHub;选项源 = 登录提供方) -->
          <Select
            v-model="oauthFilter"
            :disabled="oauthProviderOptions.length === 0"
          >
            <SelectTrigger
              class="w-full sm:w-44"
              :aria-label="t('users.oauthFilterAria')"
              data-testid="users-oauth-filter"
            >
              <SelectValue :placeholder="t('users.oauthFilterAll')" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{{ t('users.oauthFilterAll') }}</SelectItem>
              <SelectItem
                v-for="p in oauthProviderOptions"
                :key="p.id"
                :value="p.id"
              >
                {{ p.label }}
              </SelectItem>
            </SelectContent>
          </Select>
          <!-- UNQUADBIUM_V1 令⑦:状态筛选(词表 = 统一状态语汇) -->
          <Select v-model="statusFilter">
            <SelectTrigger
              class="w-full sm:w-36"
              :aria-label="t('users.statusFilterAria')"
              data-testid="users-status-filter"
            >
              <SelectValue :placeholder="t('users.statusFilterAll')" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{{ t('users.statusFilterAll') }}</SelectItem>
              <SelectItem value="active">{{ t('status.active') }}</SelectItem>
              <SelectItem value="disabled">{{ t('status.inactive') }}</SelectItem>
            </SelectContent>
          </Select>
          <!-- UNQUADBIUM_V1 令⑦:邮箱域筛选(选项源 = 识别分布数据) -->
          <Select
            v-model="emailDomainFilter"
            :disabled="emailDomainOptions.length === 0"
          >
            <SelectTrigger
              class="w-full sm:w-44"
              :aria-label="t('users.emailDomainFilterAria')"
              data-testid="users-email-domain-filter"
            >
              <SelectValue :placeholder="t('users.emailDomainFilterAll')" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{{ t('users.emailDomainFilterAll') }}</SelectItem>
              <SelectItem
                v-for="d in emailDomainOptions"
                :key="d.value"
                :value="d.value"
              >
                {{ d.label }}
              </SelectItem>
            </SelectContent>
          </Select>
          <SearchInput
            v-model="query"
            :placeholder="t('users.searchPlaceholder')"
            testid="users-search"
          />
          <!-- ATLAS_V1 D7:手动创建用户 -->
          <template #actions>
            <Button @click="openCreateUser">
              <MorphIcon :icon="UserPlus" reducedMotion="user" data-icon="inline-start" />
              {{ t('users.createUser') }}
            </Button>
          </template>
        </FilterBar>
        <!-- CRAFT_V1 D10: 常驻渲染 + 刷新 overlay;骨架仅首载 -->
        <div class="relative">
        <div
          v-if="usersHandle.phase.value === 'loading'"
          class="flex flex-col gap-2"
        >
          <Skeleton
            v-for="i in 6"
            :key="i"
            class="h-10"
          />
        </div>
        <!-- SPECTRUM D7:错误/空双分 —— 失败态才出重试,此前错误被渲染成纯空误导 -->
        <Empty
          v-else-if="usersHandle.error.value"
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
          v-else-if="rows.length === 0"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('users.empty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <template v-else>
          <BatchToolbar
            :count="batch.count.value"
            :busy="batchBusy"
            @action="runBatch"
            @clear="batch.clear()"
          />
          <!-- OBSIDIAN_V1 D1(要求⑤):列序按 TABLE_ORDERS.entity 归位
               check → identity → attribute×N → status → time → action;
               窄屏由 COL 的 base/md 两档收缩而非砍列(C-F;旧断点砍列形态退役)。
               实测记录:本表曾试去 `fixed` 走自动布局 ⇒ 8/8 单元格被裁且表体仍横滑
               (auto 布局下长邮箱的 min-content 撑住列宽,`min-w-0` 对表格单元无效),
               故维持 `fixed`:列宽严格照档位,重叠由 TableCell 基线截断根除。
               窄容器(<46rem)由 `StackTable` 统一转「标签 + 值」卡片档,9 列全可达;
               宽档仍走 `fixed` 真表,列宽照档位、重叠由 `TableCell` 基线截断根除。 -->
          <StackTable :caption="t('nav.adminUsersList')">
            <template #mobile>
              <MobileCardList :rows="rows">
                <MobileCard
                  v-for="row in rows"
                  :key="row.user.id"
                  :title="row.user.username"
                  :testid="`user-mobile-${row.user.id}`"
                  :selected="batch.selected.value.has(row.user.id)"
                  @click="goProfile(row, $event)"
                >
                  <template #leading>
                    <span @click.stop>
                      <BatchRowCheckbox
                        :ids="batch.selected.value"
                        :id="row.user.id"
                        :label="row.user.username"
                        :disabled="isLocked(row)"
                        @toggle="batch.toggle(row.user.id)"
                      />
                    </span>
                  </template>
                  <template #badge>
                    <div class="flex flex-wrap justify-end gap-1">
                      <Badge :variant="roleOf(row).variant" :class="roleOf(row).class">{{ roleOf(row).label }}</Badge>
                      <Badge v-if="row.user.is_initial_admin" variant="outline" class="min-w-0 gap-1">
                        <MorphIcon :icon="ShieldCheck" reducedMotion="user" class="size-3 shrink-0" />
                        <span class="min-w-0 break-words">{{ t('users.initialAdmin') }}</span>
                      </Badge>
                      <EmailVerificationBadge v-if="row.user.email" :email="row.user.email" :verified="row.user.email_verified" />
                    </div>
                  </template>
                  <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                    <MobileCardField v-if="row.user.email" :label="t('users.columnEmail')" span="full">
                      {{ row.user.email }}
                    </MobileCardField>
                    <MobileCardField :label="t('wallet.balance')">
                      <span class="font-mono tabular-nums">{{ formatUsd(row.wallet?.balance ?? 0) }}</span>
                    </MobileCardField>
                    <MobileCardField :label="`v${'token'}`">
                      <span class="text-muted-foreground">v{{ row.token_version }}</span>
                    </MobileCardField>
                    <MobileCardField :label="t('users.columnLastLogin')">
                      <span v-if="row.user.last_login_at">{{ formatDateTime(row.user.last_login_at) }}</span>
                      <span v-else>{{ EMPTY_VALUE }}</span>
                    </MobileCardField>
                  </div>
                  <template #actions>
                    <span @click.stop class="flex flex-wrap items-center gap-1.5">
                      <Switch
                        :model-value="row.user.is_active"
                        :disabled="isLocked(row) || statusBusy === row.user.id"
                        :aria-label="row.user.username"
                        @update:model-value="(v: boolean) => setUserStatus(row, v)"
                      />
                      <Button variant="outline" size="sm" @click.stop="router.push(userProfilePath(row.user))">{{ t('users.viewProfileAction') }}</Button>
                      <Button variant="outline" size="sm" @click.stop="router.push(`/console/usage/user/${row.user.id}`)">{{ t('users.viewUsageAction') }}</Button>
                      <Button variant="outline" size="sm" @click.stop="openWallet(row)">{{ t('aurum.wallet.action') }}</Button>
                      <Button variant="outline" size="sm" @click.stop="openProfile(row)">{{ t('users.profileAction') }}</Button>
                      <Button variant="outline" size="sm" @click.stop="openResetPassword(row)">{{ t('users.resetPasswordAction') }}</Button>
                      <Button v-if="!isLocked(row)" variant="destructive" size="sm" :disabled="deleteBusy === row.user.id" @click.stop="deleteUser(row)">{{ t('users.deleteAction') }}</Button>
                    </span>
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
                <TableHead :class="COL.name.cls" data-col-display="identity" :aria-sort="ariaSort('username')">
                  <Button
                    variant="ghost"
                    size="sm"
                    class="-ml-2 h-8 gap-1 px-2 font-medium"
                    data-testid="users-sort-username"
                    :aria-label="t('users.sortByColumn', { column: t('users.columnUsername') })"
                    @click="toggleSort('username')"
                  >
                    {{ t('users.columnUsername') }}
                    <MorphIcon :icon="sortIcon('username')" reducedMotion="user" class="size-3.5 shrink-0" />
                  </Button>
                </TableHead>
                <!-- STRATUM D13(要求⑪):`v{n}` 版本标记不是数量 ⇒ 由 num 档改判 badge 档
                     (左贴);表头与单元格仍吃同一字符串(一列一串的口径不变) -->
                <TableHead :class="COL.badge.cls" data-col-display="metric">
                  {{ t('users.columnTokenVersion') }}
                </TableHead>
                <!-- WO-120 令③:用户管理显示余额(列表行批量出参;与钱包对话框同口径) -->
                <!-- 业主令⑮:余额列可排序(balance asc/desc,tie-break = 用户名) -->
                <TableHead :class="COL.num.cls" data-col-display="metric" :aria-sort="ariaSort('balance')">
                  <Button
                    variant="ghost"
                    size="sm"
                    class="-ml-2 h-8 gap-1 px-2 font-medium"
                    data-testid="users-sort-balance"
                    :aria-label="t('users.sortByColumn', { column: t('wallet.balance') })"
                    @click="toggleSort('balance')"
                  >
                    {{ t('wallet.balance') }}
                    <MorphIcon :icon="sortIcon('balance')" reducedMotion="user" class="size-3.5 shrink-0" />
                  </Button>
                </TableHead>
                <!-- BROMINE_V1 D2（令③）：时间列前移；状态列紧邻操作列。 -->
                <TableHead :class="COL.datetime.cls" data-col-display="metric" data-col-priority="secondary">{{ t('users.columnLastLogin') }}</TableHead>
                <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('metrics.status') }}</TableHead>
                <TableHead :class="COL.action.cls" data-col-display="action" />
              </TableRow>
            </TableHeader><TableBody>
              <!-- APEX_V1 D2(要求②):整行可点直达用户信息页(键盘可达);
                   NEXUS_V2 D7:行级 v-memo,勾选切换只重渲染受影响行(性能契约) -->
              <!-- 批5/O-99:选择依赖移入 BatchRowCheckbox(键级响应式),行 memo 免选择依赖 ⇒ toggleAll 零整表 re-patch -->
              <TableRow
                v-for="row in rows"
                :key="row.user.id"
                data-testid="users-row"
                v-memo="[row, isLocked(row), statusBusy === row.user.id]"
                class="cursor-pointer"
                tabindex="0"
                @click="goProfile(row, $event)"
                @keydown.enter="router.push(userProfilePath(row.user))"
              >
                <TableCell :class="COL.check.cls">
                  <!-- ZENITH D10 可选集 + ORION_V1 D12:锁定行(自我 ‖ 初始管理员)
                       渲染**置灰禁用**勾选框 —— 管理员不可框选但视觉完整 -->
                  <BatchRowCheckbox
                    :ids="batch.selected.value"
                    :id="row.user.id"
                    :label="row.user.username"
                    :disabled="isLocked(row)"
                    @toggle="batch.toggle(row.user.id)"
                  />
                </TableCell>
                <TableCell :class="COL.name.cls">
                  <!-- OBSIDIAN_V2 D1(要求①):身份列合流,注册时间退到用户信息页(APEX D1 已聚合);
                       9 列 → 7 列,md 名义总宽 848px ≤ 896px 预算。
                       LUMEN D10(要求⑨):每行自带其名(用户名 / 邮箱),宽档名隐藏 =
                       与堆叠档 `data-col-label` 严格对称,两档都不重名也不无名。
                       角色与「初始管理员」是**身份限定语**(随用户名同读才有意义)⇒ 不另成名。 -->
                  <KvRow :label="t('users.columnUsername')">
                    <TruncatedText
                      class="font-medium"
                      :text="row.user.username"
                    />
                    <Badge
                      :variant="roleOf(row).variant"
                      :class="roleOf(row).class"
                    >
                      {{ roleOf(row).label }}
                    </Badge>
                    <!-- ORBIT_V1 D4:初始管理员徽标(部署锚点) -->
                    <Badge
                      v-if="row.user.is_initial_admin"
                      variant="outline"
                      class="min-w-0 gap-1"
                    >
                      <MorphIcon :icon="ShieldCheck" reducedMotion="user" class="size-3 shrink-0" />
                      <TruncatedText :text="t('users.initialAdmin')" />
                    </Badge>
                  </KvRow>
                  <!-- ATLAS_V1 D5:邮箱 + 验证状态标准标记(三态) -->
                  <KvRow
                    v-if="row.user.email"
                    class="text-xs"
                    :label="t('users.columnEmail')"
                  >
                    <TruncatedText :text="row.user.email" />
                    <EmailVerificationBadge
                      :email="row.user.email"
                      :verified="row.user.email_verified"
                    />
                  </KvRow>
                </TableCell>
                <!-- STRATUM D13(要求⑪):`v{n}` 是**版本标记**而非数量 ⇒ 不走 `num` 档
                     (num = 右贴 + tabular-nums 的数值轨);改吃左贴的标记档 -->
                <TableCell :class="[COL.badge.cls, 'text-muted-foreground']">
                  <TruncatedText :text="`v${row.token_version}`" />
                </TableCell>
                <!-- WO-120 令③:余额列(缺省 0 也如实呈现,不显示空) -->
                <TableCell :class="[COL.num.cls, 'font-mono tabular-nums']">
                  {{ formatUsd(row.wallet?.balance ?? 0) }}
                </TableCell>
                <!-- HARMONY_V1 D9:最近登录快照(UserPublic.last_login 兑现) -->
                <!-- CLARITY D8(要求⑦/V25):时间是可预测列 ⇒ 全值直出、禁省略件;
                     IP 是不可预测列(实测 IPv6 286.6px 超任何档)⇒ 退到浮层明细
                     (与 `ttft` 同口径,不再与时间挤同一格做两行截断) -->
                <TableCell :class="[COL.datetime.cls, 'text-muted-foreground']">
                  <AppTooltip
                    v-if="row.user.last_login_at"
                    :label="row.user.last_login_ip ?? ''"
                    :disabled="!row.user.last_login_ip"
                    content-class="max-w-80 break-all"
                  >
                    <!-- RHODIUM D12(要求⑫):触发元素必须是**有宽度的块**。
                         旧形态是 inline `<span>`(盒宽 = 墨迹宽)⇒ 格内空白区不派发
                         pointer 事件(悬停无反应),且浮层锚在偏心的窄盒上。 -->
                    <span class="block min-w-0">{{ formatDateTime(row.user.last_login_at) }}</span>
                  </AppTooltip>
                  <span v-else>{{ EMPTY_VALUE }}</span>
                </TableCell>                <TableCell :class="COL.state.cls">
                  <Switch
                    :model-value="row.user.is_active"
                    :disabled="isLocked(row) || statusBusy === row.user.id"
                    :aria-label="row.user.username"
                    @update:model-value="(v: boolean) => setUserStatus(row, v)"
                  />
                </TableCell>

                <TableCell :class="COL.action.cls">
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
                    <DropdownMenuContent align="end" class="min-w-48">
                      <!-- NOVA_V1 D3:查看资料(用户信息页) -->
                      <DropdownMenuItem @click="router.push(userProfilePath(row.user))">
                        <MorphIcon :icon="CircleUserRound" reducedMotion="user" />
                        {{ t('users.viewProfileAction') }}
                      </DropdownMenuItem>
                      <!-- GRANITE_V1 D8:查看用量(深链全局用量并预填用户筛选) -->
                      <DropdownMenuItem @click="router.push(`/console/usage/user/${row.user.id}`)">
                        <MorphIcon :icon="ChartColumn" reducedMotion="user" />
                        {{ t('users.viewUsageAction') }}
                      </DropdownMenuItem>
                      <!-- AURUM_V1 D6:钱包(调整余额 + 流水) -->
                      <DropdownMenuItem @click="openWallet(row)">
                        <MorphIcon :icon="Wallet" reducedMotion="user" />
                        {{ t('aurum.wallet.action') }}
                      </DropdownMenuItem>
                      <DropdownMenuItem @click="openProfile(row)">
                        <MorphIcon :icon="Pencil" reducedMotion="user" />
                        {{ t('users.profileAction') }}
                      </DropdownMenuItem>
                      <!-- RUBIDIUM_V1 D5/V364(第五十一次业主后令⑦):测试人员开关
                           撤出列表列(不常用),收编进行操作菜单勾选项;
                           后端 is_tester 字段与门禁零改动。 -->
                      <DropdownMenuSeparator />
                      <DropdownMenuCheckboxItem
                        :model-value="row.user.is_tester"
                        :disabled="testerBusy === row.user.id"
                        @update:model-value="(v: boolean) => setUserTester(row, v === true)"
                        @click.stop
                      >
                        <MorphIcon :icon="FlaskConical" reducedMotion="user" />
                        {{ t('users.columnTester') }}
                      </DropdownMenuCheckboxItem>
                      <DropdownMenuItem @click="openResetPassword(row)">
                        <MorphIcon :icon="KeyRound" reducedMotion="user" />
                        {{ t('users.resetPasswordAction') }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        variant="destructive"
                        @click="revokeSessions(row)"
                      >
                        <MorphIcon :icon="ShieldOff" reducedMotion="user" />
                        {{ t('users.revokeSessionsAction') }}
                      </DropdownMenuItem>
                      <!-- ORBIT_V1 D5/D12:物理删除(自己与初始管理员行不渲染) -->
                      <DropdownMenuItem
                        v-if="!isLocked(row)"
                        variant="destructive"
                        :disabled="deleteBusy === row.user.id"
                        @click="deleteUser(row)"
                      >
                        <MorphIcon :icon="Trash2" reducedMotion="user" />
                        {{ t('users.deleteAction') }}
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <div class="mt-4">
            <PagerBar
              v-model:page="page"
              v-model:page-size="pageSize"
              :total="total"
            />
          </div>
        </template>
        <LoadingOverlay :active="usersHandle.loadedOnce.value && usersHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- 编辑资料 Dialog(RECTIFY_V3 D1) -->
    <Dialog
      :open="profileDialogOpen"
      @update:open="(v: boolean) => (profileDialogOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('users.profileTitle', { name: profileTarget?.user.username ?? '' }) }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          @submit.prevent="submitProfile"
        >
          <FieldGroup>
            <Field>
              <FieldLabel for="profile-username">{{ t('users.columnUsername') }}</FieldLabel>
              <Input
                id="profile-username"
                v-model="profileUsername"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="profile-email">{{ t('users.columnEmail') }}</FieldLabel>
              <Input
                id="profile-email"
                v-model="profileEmail"
                type="email"
                autocomplete="off"
              />
            </Field>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button
              type="button"
              variant="outline"
              @click="profileDialogOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="profileSubmitting || !profileUsername.trim() || !profileEmail.trim()"
            >
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- 重置密码 Dialog -->
    <Dialog
      :open="pwdDialogOpen"
      @update:open="(v: boolean) => (pwdDialogOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('users.resetPasswordTitle', { name: pwdTarget?.user.username ?? '' }) }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          @submit.prevent="submitPassword"
        >
          <FieldGroup>
            <Field :data-invalid="!!pwdForm.errors.password">
              <FieldLabel for="new-password">{{ t('users.resetPasswordLabel') }}</FieldLabel>
              <PasswordInput
                id="new-password"
                v-model="pwdForm.values.password"
                autocomplete="new-password"
                :aria-invalid="!!pwdForm.errors.password"
                @input="pwdForm.change('password')"
                @blur="pwdForm.touch('password')"
              />
              <FieldError v-if="pwdForm.showError('password')" :errors="[pwdForm.errorMessage('password')]" />
</Field>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button
              type="button"
              variant="outline"
              @click="pwdDialogOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="pwdSubmitting"
            >
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- 创建用户 Dialog(ATLAS_V1 D7)-->
    <Dialog
      :open="createOpen"
      @update:open="(v: boolean) => (createOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('users.createUser') }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          @submit.prevent="submitCreateUser"
        >
          <FieldGroup>
            <Field :data-invalid="!!createForm.errors.username">
              <FieldLabel for="create-username">{{ t('users.columnUsername') }}</FieldLabel>
              <Input
                id="create-username"
                v-model="createForm.values.username"
                name="username"
                autocomplete="off"
                :aria-invalid="!!createForm.errors.username"
                @input="createForm.change('username')"
                @blur="createForm.touch('username')"
              />
              <FieldError v-if="createForm.showError('username')" :errors="[createForm.errorMessage('username')]" />
</Field>
            <Field :data-invalid="!!createForm.errors.password">
              <FieldLabel for="create-password">{{ t('users.resetPasswordLabel') }}</FieldLabel>
              <PasswordInput
                id="create-password"
                v-model="createForm.values.password"
                autocomplete="new-password"
                :aria-invalid="!!createForm.errors.password"
                @input="createForm.change('password')"
                @blur="createForm.touch('password')"
              />
              <FieldError v-if="createForm.showError('password')" :errors="[createForm.errorMessage('password')]" />
            </Field>
            <Field :data-invalid="!!createForm.errors.email">
              <FieldLabel for="create-email">{{ t('users.columnEmail') }}</FieldLabel>
              <Input
                id="create-email"
                v-model="createForm.values.email"
                type="email"
                autocomplete="off"
                :placeholder="EMPTY_VALUE"
                :aria-invalid="!!createForm.errors.email"
                @input="createForm.change('email')"
                @blur="createForm.touch('email')"
              />
              <FieldError v-if="createForm.showError('email')" :errors="[createForm.errorMessage('email')]" />
            </Field>
            <template v-if="(createForm.values.email ?? '').trim() !== ''">
              <Field orientation="horizontal">
                <Switch
                  id="create-email-verified"
                  :model-value="createEmailVerified"
                  @update:model-value="(v: boolean) => (createEmailVerified = v)"
                />
                <FieldLabel for="create-email-verified">{{ t('users.emailVerifiedSwitch') }}</FieldLabel>
              </Field>
            </template>
            <!-- YTTERBIUM_V1 D2(业主令②):「设为管理员」开关已删 —— 管理员 = 首个
                 注册用户,建户恒普通用户(后端 is_admin 字段同批删除) -->
            <!-- 15D D09:测试人员与管理员正交;创建态即可复合身份 -->
            <Field orientation="horizontal">
              <Switch
                id="create-is-tester"
                :model-value="createIsTester"
                @update:model-value="(v: boolean) => (createIsTester = v)"
              />
              <FieldLabel for="create-is-tester">{{ t('users.columnTester') }}</FieldLabel>
            </Field>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button
              type="button"
              variant="outline"
              @click="createOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="createSubmitting"
            >
              {{ t('common.create') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- 钱包 Dialog(AURUM_V1 D6/D7):上半 = 调整表单;下半 = 流水分页表(时间倒序) -->
    <Dialog
      :open="walletDialogOpen"
      @update:open="(v: boolean) => (walletDialogOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ t('aurum.wallet.title', { name: walletTarget?.user.username ?? '' }) }}</DialogTitle>
        </DialogHeader>
        <KvRow class="text-base" :label="t('wallet.balance')">
          <span class="font-mono text-lg font-medium tabular-nums">{{ formatUsd(walletBalance) }}</span>
        </KvRow>
        <!-- 调整表单:金额带符号 USD(正充值/负扣减),成功后重拉余额与流水 -->
        <form
          novalidate
          @submit.prevent="submitAdjust"
        >
          <FieldGroup>
            <div class="grid gap-4 sm:grid-cols-(--grid-cols-labelform)">
              <Field>
                <FieldLabel for="wallet-amount">{{ t('aurum.wallet.adjustAmount') }}</FieldLabel>
                <Input
                  id="wallet-amount"
                  v-model="walletAmountInput"
                  type="text"
                  inputmode="decimal"
                  autocomplete="off"
                  placeholder="+10.00 / -5.00"
                />
              </Field>
              <Field>
                <FieldLabel for="wallet-memo">{{ t('aurum.wallet.memo') }}</FieldLabel>
                <Input
                  id="wallet-memo"
                  v-model="walletMemo"
                  type="text"
                  autocomplete="off"
                  maxlength="256"
                />
              </Field>
            </div>
          </FieldGroup>
          <DialogFooter class="mt-2">
            <!-- SUMMIT_V1 D4:钱包面板保留「连续调整」语义(调整成功不自动关,
                 余额/流水就地更新);显式「完成」关闭钮收口对话框终态 -->
            <Button
              type="button"
              size="sm"
              variant="outline"
              @click="walletDialogOpen = false"
            >
              {{ t('common.close') }}
            </Button>
            <Button
              type="submit"
              size="sm"
              :disabled="walletAdjustSubmitting"
            >
              <MorphIcon :icon="Wallet" reducedMotion="user" data-icon="inline-start" />
              {{ t('aurum.wallet.submit') }}
            </Button>
          </DialogFooter>
        </form>
        <!-- 流水分页表 -->
        <div class="mt-2 flex items-center justify-between">
          <h4 class="text-sm font-medium">
            {{ t('aurum.wallet.transactions') }}
          </h4>
        </div>
        <div class="relative">
          <div
            v-if="walletHandle.phase.value === 'loading'"
            class="flex flex-col gap-2"
          >
            <Skeleton
              v-for="i in 4"
              :key="i"
              class="h-9"
            />
          </div>
          <p
            v-else-if="walletTx.length === 0"
            class="py-4 text-center text-sm text-muted-foreground"
          >
            {{ t('aurum.wallet.empty') }}
          </p>
          <template v-else>
            <!-- FRANCIUM_V1 D3(令②):列序 = 类型 → 金额 → 余额 → 时间 → 说明;
                 与 WalletPage 同数据同序。C-C 零无档列:各列一律落 COL 档。 -->
            <StackTable :caption="t('aurum.wallet.transactions')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('aurum.wallet.colKind') }}</TableHead>
                  <TableHead :class="COL.num.cls" data-col-display="metric">
                    {{ t('aurum.wallet.colAmount') }}
                  </TableHead>
                  <TableHead :class="COL.num.cls" data-col-display="metric">
                    {{ t('aurum.wallet.colBalanceAfter') }}
                  </TableHead>
                  <TableHead :class="COL.datetime.cls" data-col-display="metric" data-col-priority="secondary">{{ t('aurum.wallet.colTime') }}</TableHead>
                </TableRow>
              </TableHeader><TableBody>
                <TableRow
                  v-for="tx in walletTx"
                  :key="tx.id"
                >
                  <TableCell :class="COL.name.cls">
                    <span class="flex min-w-0 flex-col gap-1">
                      <Badge :variant="kindBadge(tx.kind).variant" class="w-fit">
                        {{ kindBadge(tx.kind).label }}
                      </Badge>
                      <TruncatedText
                        class="text-xs text-muted-foreground"
                        :text="tx.memo || EMPTY_VALUE"
                        :aria-label="t('aurum.wallet.colMemo')"
                      />
                    </span>
                  </TableCell>
                  <TableCell
                    :class="[COL.num.cls, 'font-mono', amountToneOf(tx.kind, tx.amount)]"
                  >
                    {{ amountText(tx.kind, tx.amount) }}
                  </TableCell>
                  <TableCell :class="[COL.num.cls, 'font-mono']">
                    {{ formatUsd(tx.balance_after) }}
                  </TableCell>
                  <TableCell :class="[COL.datetime.cls, 'text-muted-foreground']">
                    {{ formatDateTime(tx.created_at) }}
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              v-model:page="walletTxPage"
              v-model:page-size="walletTxPageSize"
              :total="walletTotal"
              :persist-page-size="false"
              @update:page="walletHandle.run()"
              @update:page-size="onWalletTxPageSize"
            />
          </template>
          <LoadingOverlay :active="walletHandle.loadedOnce.value && walletHandle.loading.value" />
        </div>
      </DialogContent>
    </Dialog>
  </div>
</template>
