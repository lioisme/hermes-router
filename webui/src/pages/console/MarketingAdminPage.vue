<script setup lang="ts">
/**
 * 营销管理页(WO-165 令①②③④⑥⑦⑨⑩⑪)。
 *
 * 六 Tab:任务 / 奖励 / 门槛 / 投放 / 领取记录 / 已发卡。
 * 任务 = 原子条件列表(驱动 manifest 泛化渲染);门槛 = 可复用资格;
 * 投放 = 奖励 + 门槛,用户直接领取。页面零具体任务类型分支。
 */
import { Eye, Pencil, Plus, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, nextTick, reactive, ref, watch } from 'vue'
import {
  apiErrorMessage,
  clientWhitelistApi,
  providerInstancesApi,
  rewardsApi,
  type MarketingDriverManifestDto,
  type QuotaCardDto,
  type RewardConditionWriteDto,
  type RewardDropAdminDto,
  type RewardDropWriteBody,
  type RewardGateDto,
  type RewardGateWriteBody,
  type RewardItemDto,
  type RewardItemWriteBody,
  type RewardTaskAdminDto,
  type RewardTaskWriteBody,
} from '@/api'
import { t } from '@/locales'
import {
  conditionSummary,
  rewardErrorDetail,
  tKey,
  type MarketingSources,
  type RewardErrorDetail,
} from '@/lib/domain/marketing'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { useTimeoutFn } from '@vueuse/core'
import { useAsyncData } from '@/composables/useAsyncData'
import { SEARCH_DEBOUNCE_MS } from '@/lib/list'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useTabView } from '@/composables/useTabView'
import { useConfirm } from '@/composables/useConfirm'
import { notifyBatchResult, notifyFromApiError, notifySuccess } from '@/lib/notify'
import { formatDateTime, formatDateOnly, EMPTY_VALUE } from '@/lib/format'
import { formatNumber } from '@/lib/money'
import { usePublicConfigStore } from '@/stores/public-config'
import { useUiStore } from '@/stores/ui'
import {
  BatchToolbar,
  DatePicker,
  FilterBar,
  KvRow,
  MultiSelectCombobox,
  NumberInput,
  PagerBar,
  SearchInput,
  PageHeader,
  QuotaCardsTable,
  RowActions,
  StackTable,
  StatusSwitchCell,
  TablePanelSkeleton,
  TruncatedText,
  MarketingConditionEditor,
} from '@/lib/components'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Checkbox } from '@/components/ui/checkbox'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { COL } from '@/lib/columns'

const config = usePublicConfigStore()
const ui = useUiStore()
const { ask } = useConfirm()

// 视觉顺序 = 基础实体在前;缺省仍落「任务」(管理主操作,兼容既有深链/旅程)。
const TABS = ['items', 'gates', 'tasks', 'drops', 'claims', 'cards'] as const
const { tab } = useTabView<string>(TABS, 'tasks')

// ─── 条件驱动 manifest(单注册表) / 选项源 ──
const driversHandle = useAsyncData(signal => rewardsApi.conditionDrivers(signal))
const conditionDrivers = computed<MarketingDriverManifestDto[]>(() => driversHandle.data.value ?? [])

const itemPage = ref(1)
const gatePage = ref(1)
const itemQuery = ref('')
const gateQuery = ref('')
const itemsHandle = useAsyncData(
  signal => rewardsApi.adminItems(itemPage.value, ui.listPageSize, signal, itemQuery.value.trim() || undefined),
  { arrayKey: 'data' },
)
const items = computed(() => itemsHandle.data.value?.data ?? [])
const itemsTotal = computed(() => itemsHandle.data.value?.total ?? 0)
const gatesHandle = useAsyncData(
  signal => rewardsApi.adminGates(gatePage.value, ui.listPageSize, signal, gateQuery.value.trim() || undefined),
  { arrayKey: 'data' },
)
const gates = computed(() => gatesHandle.data.value?.data ?? [])
const gatesTotal = computed(() => gatesHandle.data.value?.total ?? 0)
const itemSearch = useTimeoutFn(() => { itemPage.value = 1; void itemsHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
const gateSearch = useTimeoutFn(() => { gatePage.value = 1; void gatesHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(itemQuery, () => itemSearch.start())
watch(gateQuery, () => gateSearch.start())
// 表单选项需要完整候选集；表格分页只影响列表，不影响下拉可选范围。
const itemOptionsHandle = useAsyncData(signal => rewardsApi.adminItems(1, 200, signal), { arrayKey: 'data' })
const optionItems = computed(() => itemOptionsHandle.data.value?.data ?? [])
const gateOptionsHandle = useAsyncData(signal => rewardsApi.adminGates(1, 200, signal), { arrayKey: 'data' })
const optionGates = computed(() => gateOptionsHandle.data.value?.data ?? [])
const modelOptionsHandle = useAsyncData(signal => rewardsApi.modelOptions(signal))
const modelOptions = computed(() => modelOptionsHandle.data.value ?? [])
const clientsHandle = useAsyncData(signal => clientWhitelistApi.list(signal))
const clients = computed(() => clientsHandle.data.value ?? [])
const instancesHandle = useAsyncData(() => providerInstancesApi.list(1, 200), { arrayKey: 'provider_instances' })
const instances = computed(() => instancesHandle.data.value?.provider_instances ?? [])

const providerOptions = computed(() => config.oauthProviders.map(p => ({
  value: p.id,
  label: config.oauthProviderLabel(p.id),
})))
const clientOptions = computed(() => clients.value.map(c => ({ value: c.name, label: c.display_name || c.name })))
const instanceOptions = computed(() => instances.value.map(i => ({ value: i.id, label: i.display_name || i.slug || i.id })))
const modelValueOptions = computed(() => modelOptions.value.map(m => ({ value: String(m.id), label: m.name })))

const sources = computed<MarketingSources>(() => ({
  providers: providerOptions.value,
  clients: clientOptions.value,
  instances: instanceOptions.value,
  models: modelValueOptions.value,
}))

const itemOptions = computed(() => optionItems.value.map(i => ({ value: String(i.id), label: i.title || t('marketing.unnamedReward') })))
const itemLabels = computed(() => Object.fromEntries(itemOptions.value.map(o => [o.value, o.label])))
const gateOptions = computed(() => optionGates.value.map(g => ({ value: String(g.id), label: g.title || g.code })))
const gateLabels = computed(() => Object.fromEntries(gateOptions.value.map(o => [o.value, o.label])))
const modelLabels = computed(() => Object.fromEntries(modelValueOptions.value.map(o => [o.value, o.label])))

function formatLimit(value: number | null): string {
  return value === null ? t('marketing.limitUnlimited') : formatNumber(value)
}

/** 奖励短行:Token / 有效期 / 库存(表格 chip 与详情共用)。 */
function rewardFacts(item: RewardItemDto): string {
  const parts = [
    t('rewards.rewardQuota', { tokens: formatNumber(item.tokens) }),
    item.valid_days > 0
      ? t('rewards.rewardDays', { days: String(item.valid_days) })
      : t('rewards.rewardNoExpiry'),
  ]
  if (item.stock_remaining !== null) parts.push(t('rewards.stockRemaining', { n: String(item.stock_remaining) }))
  // 每段自带其名(rewardQuota/rewardDays/stockRemaining);用 ` / ` 而非 V29 禁用的
  // `·` 融合形态,保持门禁与可读性。
  return parts.join(' / ')
}

function itemModelsText(item: RewardItemDto): string {
  return item.models.map(m => m.name).join(', ') || EMPTY_VALUE
}

function gateConditionText(kind: string, params: Record<string, unknown>): string {
  return conditionSummary({ driver: kind, params }, conditionDrivers.value, sources.value)
}

/** 领取证据 = 门槛快照；表格只呈现可读进度，不再裸露 JSON。 */
function claimEvidenceText(evidence: Record<string, unknown> | null): string {
  if (!evidence) return EMPTY_VALUE
  const gates = Array.isArray(evidence.gates) ? evidence.gates : []
  if (gates.length === 0) return EMPTY_VALUE
  const scalar = (value: unknown): string =>
    typeof value === 'string' || typeof value === 'number' ? String(value) : ''
  return gates
    .map((gate) => {
      const g = gate as Record<string, unknown>
      const label = scalar(g.kind) || scalar(g.code)
      const current = scalar(g.current) || '—'
      const target = scalar(g.target) || '∞'
      return `${label} ${current}/${target}`
    })
    .join(' / ')
}

const WINDOW_KEY = {
  pending: 'marketing.windowPending',
  active: 'marketing.windowActive',
  ended: 'marketing.windowEnded',
} as const

function windowState(start: string | null | undefined, end: string | null | undefined): keyof typeof WINDOW_KEY {
  const now = Date.now() / 1000
  const from = start ? Date.parse(start) / 1000 : Number.NaN
  const until = end ? Date.parse(end) / 1000 : Number.NaN
  if (Number.isFinite(from) && from > now) return 'pending'
  if (Number.isFinite(until) && until < now) return 'ended'
  return 'active'
}

function windowText(start: string | null | undefined, end: string | null | undefined): string {
  const fmt = (v: string | null | undefined) => (v ? formatDateOnly(v) : '')
  const a = fmt(start)
  const b = fmt(end)
  if (!a && !b) return EMPTY_VALUE
  return `${a || '…'} ~ ${b || '…'}`
}

function dateToStart(date: string | null): number | null {
  return date ? Date.parse(`${date}T00:00:00Z`) / 1000 : null
}

function dateToEnd(date: string | null): number | null {
  return date ? Date.parse(`${date}T23:59:59Z`) / 1000 : null
}

function isoToDate(value: string | null | undefined): string | null {
  return value ? formatDateOnly(value) : null
}

// ─── 写接口错误 → 对话框文案 + 按 param 定位 ──
type FormKind = 'task' | 'item' | 'gate' | 'drop'
const FIELD_IDS: Record<FormKind, Record<string, string>> = {
  task: {
    title: 'task-title',
    description: 'task-desc',
    gate_ids: 'task-gates',
    item_ids: 'task-items',
    starts_at: 'task-start',
    ends_at: 'task-end',
    daily_limit: 'task-daily',
    total_limit: 'task-total',
    per_user_limit: 'task-per-user',
  },
  item: {
    title: 'item-title',
    tokens: 'item-tokens',
    valid_days: 'item-days',
    stock_total: 'item-stock',
    model_ids: 'item-models',
  },
  gate: {
    title: 'gate-title',
    description: 'gate-desc',
    kind: 'gate-conditions',
    params: 'gate-conditions',
  },
  drop: {
    title: 'drop-title',
    description: 'drop-desc',
    starts_at: 'drop-start',
    ends_at: 'drop-end',
    daily_limit: 'drop-daily',
    total_limit: 'drop-total',
    per_user_limit: 'drop-per-user',
    item_ids: 'drop-items',
    gate_ids: 'drop-gates',
  },
}

function saveFailure(e: unknown): RewardErrorDetail {
  notifyFromApiError(e)
  return rewardErrorDetail(e) ?? { message: apiErrorMessage(e), param: null }
}

async function focusParam(kind: FormKind, param: string | null): Promise<void> {
  if (!param) return
  const id = FIELD_IDS[kind][param]
  if (!id) return
  await nextTick()
  document.getElementById(id)?.focus()
}

// ─── 任务 ──
const taskPage = ref(1)
const taskSize = computed({
  get: () => ui.listPageSize,
  set: (v: number) => { ui.listPageSize = v; taskPage.value = 1; void tasksHandle.run() },
})
const taskQuery = ref('')
const tasksHandle = useAsyncData(
  signal => rewardsApi.adminTasks(taskPage.value, taskSize.value, signal, taskQuery.value.trim() || undefined),
  { arrayKey: 'data', queryKey: ['marketing', 'tasks', taskPage.value, taskSize.value, taskQuery.value] },
)
const tasks = computed(() => tasksHandle.data.value?.data ?? [])
const tasksTotal = computed(() => tasksHandle.data.value?.total ?? 0)
const taskSearch = useTimeoutFn(() => { taskPage.value = 1; void tasksHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(taskQuery, () => taskSearch.start())

const taskOpen = ref(false)
const taskEditing = ref<RewardTaskAdminDto | null>(null)
const taskSaving = ref(false)
const taskError = ref<RewardErrorDetail | null>(null)
const taskForm = reactive({
  gateIds: [] as string[],
  title: '',
  description: '',
  isEnabled: true,
  dailyLimit: undefined as number | undefined,
  totalLimit: undefined as number | undefined,
  perUserLimit: undefined as number | undefined,
  startsAt: null as string | null,
  endsAt: null as string | null,
  itemIds: [] as string[],
})

function openCreateTask() {
  taskEditing.value = null
  taskError.value = null
  Object.assign(taskForm, {
    gateIds: [],
    title: '',
    description: '',
    isEnabled: true,
    dailyLimit: 0,
    totalLimit: undefined,
    perUserLimit: undefined,
    startsAt: null,
    endsAt: null,
    itemIds: [],
  })
  taskOpen.value = true
}

function openEditTask(row: RewardTaskAdminDto) {
  taskEditing.value = row
  taskError.value = null
  Object.assign(taskForm, {
    gateIds: row.gate_ids.map(String),
    title: row.title,
    description: row.description,
    isEnabled: row.is_enabled,
    dailyLimit: row.daily_limit ?? 0,
    totalLimit: row.total_limit ?? undefined,
    perUserLimit: row.per_user_limit ?? undefined,
    startsAt: isoToDate(row.starts_at),
    endsAt: isoToDate(row.ends_at),
    itemIds: row.item_ids.map(String),
  })
  taskOpen.value = true
}

async function saveTask() {
  taskError.value = null
  if (!taskForm.gateIds.length) {
    taskError.value = { message: t('marketing.gateRequired'), param: 'gate_ids' }
    await focusParam('task', 'gate_ids')
    return
  }
  const body: RewardTaskWriteBody = {
    gate_ids: taskForm.gateIds.map(Number),
    title: taskForm.title.trim(),
    description: taskForm.description.trim(),
    is_enabled: taskForm.isEnabled,
    daily_limit: taskForm.dailyLimit ?? null,
    total_limit: taskForm.totalLimit ?? null,
    per_user_limit: taskForm.perUserLimit ?? null,
    starts_at: dateToStart(taskForm.startsAt),
    ends_at: dateToEnd(taskForm.endsAt),
    item_ids: taskForm.itemIds.map(Number),
  }
  taskSaving.value = true
  try {
    if (taskEditing.value) await rewardsApi.updateTask(taskEditing.value.id, body)
    else await rewardsApi.createTask(body)
    notifySuccess('marketing.saved')
    taskOpen.value = false
    await tasksHandle.run()
  } catch (e) {
    taskError.value = saveFailure(e)
    await focusParam('task', taskError.value.param)
  } finally {
    taskSaving.value = false
  }
}

async function deleteTask(row: RewardTaskAdminDto) {
  const ok = await ask({
    title: t('marketing.deleteTaskTitle'),
    body: t('marketing.deleteTaskBody', { code: row.code }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteTask(row.id)
    notifySuccess('marketing.deleted')
    await tasksHandle.run()
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── 奖励 ──
const itemOpen = ref(false)
const itemEditing = ref<RewardItemDto | null>(null)
const itemSaving = ref(false)
const itemError = ref<RewardErrorDetail | null>(null)
const itemForm = reactive({
  title: '',
  tokens: 1000,
  validDays: 30,
  isEnabled: true,
  stockTotal: undefined as number | undefined,
  modelIds: [] as string[],
})

function openCreateItem() {
  itemEditing.value = null
  itemError.value = null
  Object.assign(itemForm, { title: '', tokens: 1000, validDays: 30, isEnabled: true, stockTotal: undefined, modelIds: [] })
  itemOpen.value = true
}

function openEditItem(row: RewardItemDto) {
  itemEditing.value = row
  itemError.value = null
  Object.assign(itemForm, {
    title: row.title,
    tokens: row.tokens,
    validDays: row.valid_days,
    isEnabled: row.is_enabled,
    stockTotal: row.stock_total ?? undefined,
    modelIds: row.models.map(m => String(m.id)),
  })
  itemOpen.value = true
}

async function saveItem() {
  itemError.value = null
  if (!itemForm.title.trim()) {
    itemError.value = { message: t('marketing.itemTitleRequired'), param: 'title' }
    await focusParam('item', 'title')
    return
  }
  const body: RewardItemWriteBody = {
    title: itemForm.title.trim(),
    tokens: itemForm.tokens,
    valid_days: itemForm.validDays,
    is_enabled: itemForm.isEnabled,
    stock_total: itemForm.stockTotal ?? null,
    model_ids: itemForm.modelIds.map(Number),
  }
  itemSaving.value = true
  try {
    if (itemEditing.value) await rewardsApi.updateItem(itemEditing.value.id, body)
    else await rewardsApi.createItem(body)
    notifySuccess('marketing.saved')
    itemOpen.value = false
    await Promise.all([itemsHandle.run(), tasksHandle.run(), dropsHandle.run()])
  } catch (e) {
    itemError.value = saveFailure(e)
    await focusParam('item', itemError.value.param)
  } finally {
    itemSaving.value = false
  }
}

async function deleteItem(row: RewardItemDto) {
  const ok = await ask({
    title: t('marketing.deleteItemTitle'),
    body: t('marketing.deleteItemBody', { code: row.code }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteItem(row.id)
    notifySuccess('marketing.deleted')
    await Promise.all([itemsHandle.run(), tasksHandle.run(), dropsHandle.run()])
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── 门槛 ──
const gateOpen = ref(false)
const gateEditing = ref<RewardGateDto | null>(null)
const gateSaving = ref(false)
const gateError = ref<RewardErrorDetail | null>(null)
const gateForm = reactive({
  title: '',
  description: '',
  condition: null as RewardConditionWriteDto | null,
  isEnabled: true,
})

function openCreateGate() {
  gateEditing.value = null
  gateError.value = null
  Object.assign(gateForm, { title: '', description: '', condition: null, isEnabled: true })
  gateOpen.value = true
}

function openEditGate(row: RewardGateDto) {
  gateEditing.value = row
  gateError.value = null
  Object.assign(gateForm, {
    title: row.title,
    description: row.description,
    condition: { driver: row.kind, params: { ...row.params } },
    isEnabled: row.is_enabled,
  })
  gateOpen.value = true
}

async function saveGate() {
  gateError.value = null
  if (!gateForm.title.trim()) {
    gateError.value = { message: t('marketing.itemTitleRequired'), param: 'title' }
    await focusParam('gate', 'title')
    return
  }
  if (!gateForm.description.trim()) {
    gateError.value = { message: t('marketing.gateDescriptionRequired'), param: 'description' }
    await focusParam('gate', 'description')
    return
  }
  const condition = gateForm.condition
  if (!condition) {
    gateError.value = { message: t('marketing.gateSingleRequired'), param: 'params' }
    await focusParam('gate', 'params')
    return
  }
  const body: RewardGateWriteBody = {
    title: gateForm.title.trim(),
    description: gateForm.description.trim(),
    kind: condition.driver,
    params: condition.params,
    is_enabled: gateForm.isEnabled,
  }
  gateSaving.value = true
  try {
    if (gateEditing.value) await rewardsApi.updateGate(gateEditing.value.id, body)
    else await rewardsApi.createGate(body)
    notifySuccess('marketing.saved')
    gateOpen.value = false
    await Promise.all([gatesHandle.run(), dropsHandle.run()])
  } catch (e) {
    gateError.value = saveFailure(e)
    await focusParam('gate', gateError.value.param)
  } finally {
    gateSaving.value = false
  }
}

async function deleteGate(row: RewardGateDto) {
  const ok = await ask({
    title: t('marketing.deleteGateTitle'),
    body: t('marketing.deleteGateBody', { code: row.code }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteGate(row.id)
    notifySuccess('marketing.deleted')
    await Promise.all([gatesHandle.run(), dropsHandle.run()])
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── 投放 ──
const dropPage = ref(1)
const dropQuery = ref('')
const dropsHandle = useAsyncData(
  signal => rewardsApi.adminDrops(dropPage.value, ui.listPageSize, signal, dropQuery.value.trim() || undefined),
  { arrayKey: 'data', queryKey: ['marketing', 'drops', dropPage.value, ui.listPageSize, dropQuery.value] },
)
const drops = computed(() => dropsHandle.data.value?.data ?? [])
const dropsTotal = computed(() => dropsHandle.data.value?.total ?? 0)
const dropSearch = useTimeoutFn(() => { dropPage.value = 1; void dropsHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(dropQuery, () => dropSearch.start())

// ─── 批量多选(四管理域;WO-166 令③) ──
const taskBatch = useBatchSelection(() => tasks.value.map(t => t.id))
const itemBatch = useBatchSelection(() => items.value.map(i => i.id))
const gateBatch = useBatchSelection(() => gates.value.map(g => g.id))
const dropBatch = useBatchSelection(() => drops.value.map(d => d.id))
const batchBusy = ref(false)

/** 行内启停单飞(busy 键 = `kind:id`);失败重取列表 = 回滚到服务端真值。 */
const rowBusy = ref<string | null>(null)
function isRowBusy(kind: 'tasks' | 'items' | 'gates' | 'drops', id: number): boolean {
  return rowBusy.value === `${kind}:${id}`
}

async function toggleEnabled(
  kind: 'tasks' | 'items' | 'gates' | 'drops',
  id: number,
  next: boolean,
  refresh: () => Promise<void>,
): Promise<void> {
  if (rowBusy.value) return
  rowBusy.value = `${kind}:${id}`
  try {
    await rewardsApi.batch(kind, [id], next ? 'enable' : 'disable')
    await refresh()
  } catch (e) {
    notifyFromApiError(e)
    await refresh().catch(() => {})
  } finally {
    rowBusy.value = null
  }
}

async function runBatch(
  kind: 'tasks' | 'items' | 'gates' | 'drops',
  selected: Set<number | string>,
  clear: () => void,
  op: 'enable' | 'disable' | 'delete',
  refresh: () => Promise<void>,
): Promise<void> {
  const ids = [...selected].map(Number)
  if (!ids.length) return
  batchBusy.value = true
  try {
    const r = await rewardsApi.batch(kind, ids, op)
    notifyBatchResult({ succeeded: r.affected, failed: r.items.filter(i => !i.ok).length })
    clear()
    await refresh()
    if (kind === 'items' || kind === 'gates') {
      await Promise.all([tasksHandle.run(), dropsHandle.run()])
    }
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    batchBusy.value = false
  }
}

const taskBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('tasks', taskBatch.selected.value, taskBatch.clear, op, () => tasksHandle.run())
const itemBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('items', itemBatch.selected.value, itemBatch.clear, op, () => itemsHandle.run())
const gateBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('gates', gateBatch.selected.value, gateBatch.clear, op, () => gatesHandle.run())
const dropBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('drops', dropBatch.selected.value, dropBatch.clear, op, () => dropsHandle.run())

const dropOpen = ref(false)
const dropEditing = ref<RewardDropAdminDto | null>(null)
const dropSaving = ref(false)
const dropError = ref<RewardErrorDetail | null>(null)
const dropForm = reactive({
  title: '',
  description: '',
  startsAt: null as string | null,
  endsAt: null as string | null,
  dailyLimit: undefined as number | undefined,
  totalLimit: undefined as number | undefined,
  perUserLimit: undefined as number | undefined,
  isEnabled: true,
  itemIds: [] as string[],
  gateIds: [] as string[],
})

function openCreateDrop() {
  dropEditing.value = null
  dropError.value = null
  Object.assign(dropForm, {
    title: '', description: '', startsAt: null, endsAt: null,
    dailyLimit: 1, totalLimit: undefined, perUserLimit: undefined,
    isEnabled: true, itemIds: [], gateIds: [],
  })
  dropOpen.value = true
}

function openEditDrop(row: RewardDropAdminDto) {
  dropEditing.value = row
  dropError.value = null
  Object.assign(dropForm, {
    title: row.title,
    description: row.description,
    startsAt: isoToDate(row.starts_at),
    endsAt: isoToDate(row.ends_at),
    dailyLimit: row.daily_limit ?? 1,
    totalLimit: row.total_limit ?? undefined,
    perUserLimit: row.per_user_limit ?? undefined,
    isEnabled: row.is_enabled,
    itemIds: row.item_ids.map(String),
    gateIds: row.gate_ids.map(String),
  })
  dropOpen.value = true
}

async function saveDrop() {
  dropError.value = null
  const body: RewardDropWriteBody = {
    title: dropForm.title.trim(),
    description: dropForm.description.trim(),
    starts_at: dateToStart(dropForm.startsAt),
    ends_at: dateToEnd(dropForm.endsAt),
    daily_limit: dropForm.dailyLimit ?? null,
    total_limit: dropForm.totalLimit ?? null,
    per_user_limit: dropForm.perUserLimit ?? null,
    is_enabled: dropForm.isEnabled,
    item_ids: dropForm.itemIds.map(Number),
    gate_ids: dropForm.gateIds.map(Number),
  }
  dropSaving.value = true
  try {
    if (dropEditing.value) await rewardsApi.updateDrop(dropEditing.value.id, body)
    else await rewardsApi.createDrop(body)
    notifySuccess('marketing.saved')
    dropOpen.value = false
    await dropsHandle.run()
  } catch (e) {
    dropError.value = saveFailure(e)
    await focusParam('drop', dropError.value.param)
  } finally {
    dropSaving.value = false
  }
}

async function deleteDrop(row: RewardDropAdminDto) {
  const ok = await ask({
    title: t('marketing.deleteDropTitle'),
    body: t('marketing.deleteDropBody', { code: row.code }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteDrop(row.id)
    notifySuccess('marketing.deleted')
    await dropsHandle.run()
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── 台账 / 卡 ──
const claimPage = ref(1)
const claimsHandle = useAsyncData(
  signal => rewardsApi.adminClaims(claimPage.value, ui.listPageSize, signal),
  { arrayKey: 'data', queryKey: ['marketing', 'claims', claimPage.value, ui.listPageSize] },
)
const claims = computed(() => claimsHandle.data.value?.data ?? [])
const claimsTotal = computed(() => claimsHandle.data.value?.total ?? 0)

const cardPage = ref(1)
const adminCardsHandle = useAsyncData(
  signal => rewardsApi.adminCards(cardPage.value, ui.listPageSize, signal),
  { arrayKey: 'data', queryKey: ['marketing', 'cards', cardPage.value, ui.listPageSize] },
)
const adminCards = computed(() => adminCardsHandle.data.value?.data ?? [])
const adminCardsTotal = computed(() => adminCardsHandle.data.value?.total ?? 0)

const detailOpen = ref(false)
const detailCard = ref<QuotaCardDto | null>(null)
function openCard(card: QuotaCardDto) {
  detailCard.value = card
  detailOpen.value = true
}

/** 任务/投放完整明细(内嵌 gates/items 全量)。 */
const rowDetailOpen = ref(false)
const rowDetail = ref<RewardTaskAdminDto | RewardDropAdminDto | null>(null)
const rowDetailKind = ref<'task' | 'drop'>('task')

function openRowDetail(kind: 'task' | 'drop', row: RewardTaskAdminDto | RewardDropAdminDto) {
  rowDetailKind.value = kind
  rowDetail.value = row
  rowDetailOpen.value = true
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('marketing.title')"
      :subtitle="t('marketing.subtitle')"
    />

    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger value="items">{{ t('marketing.tabItems') }}</TabsTrigger>
        <TabsTrigger value="gates">{{ t('marketing.tabGates') }}</TabsTrigger>
        <TabsTrigger value="tasks">{{ t('marketing.tabTasks') }}</TabsTrigger>
        <TabsTrigger value="drops">{{ t('marketing.tabDrops') }}</TabsTrigger>
        <TabsTrigger value="claims">{{ t('marketing.tabClaims') }}</TabsTrigger>
        <TabsTrigger value="cards">{{ t('marketing.tabCards') }}</TabsTrigger>
      </TabsList>

      <TabsContent value="tasks">
        <Card>
          <CardHeader>
            <CardAction>
              <Button @click="openCreateTask">
                <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                {{ t('marketing.newTask') }}
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            <FilterBar>
              <SearchInput v-model="taskQuery" :placeholder="t('common.search')" testid="marketing-tasks-search" />
            </FilterBar>
            <BatchToolbar
              :count="taskBatch.count.value"
              :busy="batchBusy"
              @action="taskBatchAction"
              @clear="taskBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="tasksHandle.phase.value === 'loading'"
              bare
              :rows="6"
              :toolbar="false"
              :pager="false"
            />
            <Empty v-else-if="tasksHandle.error.value" class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
                </EmptyMedia>
                <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <template v-else-if="tasks.length">
              <StackTable :caption="t('marketing.tasksTitle')">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.check.cls">
                      <Checkbox
                        :model-value="taskBatch.allSelected.value"
                        :indeterminate="taskBatch.someSelected.value"
                        :aria-label="t('batch.selectAll')"
                        @update:model-value="() => taskBatch.toggleAll()"
                      />
                    </TableHead>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colTitle') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colGates') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colRewards') }}</TableHead>
                    <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('marketing.colWindow') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">{{ t('marketing.colLimits') }}</TableHead>
                    <TableHead :class="COL.badge.cls">{{ t('marketing.colEnabled') }}</TableHead>
                    <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="row in tasks" :key="row.id" v-memo="[row, taskBatch.selected.value.has(row.id), rowBusy]">
                    <TableCell :class="COL.check.cls">
                      <Checkbox
                        :model-value="taskBatch.isSelected(row.id)"
                        :aria-label="row.code"
                        @update:model-value="() => taskBatch.toggle(row.id)"
                      />
                    </TableCell>
                    <TableCell :class="COL.name.cls">
                      <div class="flex min-w-0 flex-col">
                        <TruncatedText :text="row.title || row.code" class="text-sm font-medium" />
                        <span class="truncate text-xs text-muted-foreground">{{ row.code }}</span>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <div v-if="row.gates.length" class="flex flex-wrap items-center gap-1">
                        <Badge variant="secondary" class="text-2xs">{{ row.gates.length }}</Badge>
                        <Badge v-for="g in row.gates.slice(0, 2)" :key="g.id" variant="outline" class="max-w-40 truncate text-2xs">
                          {{ g.title || g.code }}
                        </Badge>
                        <Badge v-if="row.gates.length > 2" variant="outline" class="text-2xs">+{{ row.gates.length - 2 }}</Badge>
                      </div>
                      <span v-else>{{ EMPTY_VALUE }}</span>
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <div v-if="row.items.length" class="flex flex-wrap items-center gap-1">
                        <Badge variant="secondary" class="text-2xs">{{ row.items.length }}</Badge>
                        <span class="text-xs tabular-nums">
                          {{ formatNumber(row.items.reduce((n, i) => n + i.tokens, 0)) }} Token
                        </span>
                      </div>
                      <span v-else>{{ EMPTY_VALUE }}</span>
                    </TableCell>
                    <TableCell :class="COL.datetime.cls">
                      <div class="flex flex-col gap-1">
                        <span class="whitespace-nowrap">{{ windowText(row.starts_at, row.ends_at) }}</span>
                        <Badge variant="outline" class="w-fit text-2xs">{{ t(WINDOW_KEY[windowState(row.starts_at, row.ends_at)]) }}</Badge>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <div class="flex flex-wrap gap-1">
                        <Badge variant="outline" class="text-2xs">{{ t('marketing.colDailyLimit') }} {{ row.daily_limit ? formatNumber(row.daily_limit) : '∞' }}</Badge>
                        <Badge variant="outline" class="text-2xs">{{ t('marketing.colTotalLimit') }} {{ formatLimit(row.total_limit) }}</Badge>
                        <Badge variant="outline" class="text-2xs">{{ t('marketing.colPerUserLimit') }} {{ formatLimit(row.per_user_limit) }}</Badge>
                        <Badge variant="outline" class="text-2xs">{{ t('marketing.colClaimed') }} {{ formatNumber(row.claimed_total) }}</Badge>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.badge.cls">
                      <StatusSwitchCell
                        :active="row.is_enabled"
                        :disabled="isRowBusy('tasks', row.id)"
                        :label="row.title || row.code"
                        :testid="`task-enabled-${row.id}`"
                        @update:active="(v: boolean) => toggleEnabled('tasks', row.id, v, () => tasksHandle.run())"
                      />
                    </TableCell>
                    <TableCell :class="COL.action.cls">
                      <RowActions :items="[
                        { key: 'detail', label: t('marketing.detail'), icon: Eye, onSelect: () => openRowDetail('task', row) },
                        { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEditTask(row) },
                        { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteTask(row) },
                      ]"
/>
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
              <PagerBar
                class="mt-4"
                :page="taskPage"
                :page-size="taskSize"
                :total="tasksTotal"
                @update:page="(p: number) => { taskPage = p; void tasksHandle.run() }"
                @update:page-size="(s: number) => { taskSize = s }"
              />
            </template>
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.tasksEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>

      <TabsContent value="items">
        <Card>
          <CardHeader>
            <CardAction>
              <Button @click="openCreateItem">
                <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                {{ t('marketing.newItem') }}
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            <FilterBar>
              <SearchInput v-model="itemQuery" :placeholder="t('common.search')" testid="marketing-items-search" />
            </FilterBar>
            <BatchToolbar
              :count="itemBatch.count.value"
              :busy="batchBusy"
              @action="itemBatchAction"
              @clear="itemBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="itemsHandle.phase.value === 'loading'"
              bare
              :rows="6"
              :toolbar="false"
              :pager="false"
            />
            <StackTable v-else-if="items.length" :caption="t('marketing.itemsTitle')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.check.cls">
                    <Checkbox
                      :model-value="itemBatch.allSelected.value"
                      :indeterminate="itemBatch.someSelected.value"
                      :aria-label="t('batch.selectAll')"
                      @update:model-value="() => itemBatch.toggleAll()"
                    />
                  </TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colTitle') }}</TableHead>
                  <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('marketing.colTokens') }}</TableHead>
                  <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('marketing.colDays') }}</TableHead>
                  <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('marketing.colStock') }}</TableHead>
                  <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colModels') }}</TableHead>
                  <TableHead :class="COL.badge.cls">{{ t('marketing.colEnabled') }}</TableHead>
                  <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow v-for="row in items" :key="row.id" v-memo="[row, itemBatch.selected.value.has(row.id), rowBusy]">
                  <TableCell :class="COL.check.cls">
                    <Checkbox
                      :model-value="itemBatch.isSelected(row.id)"
                      :aria-label="row.code"
                      @update:model-value="() => itemBatch.toggle(row.id)"
                    />
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <div class="flex min-w-0 flex-col">
                      <TruncatedText :text="row.title || t('marketing.unnamedReward')" class="text-sm font-medium" />
                      <span class="truncate text-xs text-muted-foreground">{{ row.code }}</span>
                    </div>
                  </TableCell>
                  <TableCell :class="COL.num.cls">{{ formatNumber(row.tokens) }}</TableCell>
                  <TableCell :class="COL.num.cls">{{ row.valid_days > 0 ? row.valid_days : t('rewards.rewardNoExpiry') }}</TableCell>
                  <TableCell :class="COL.num.cls">
                    {{ row.stock_remaining === null ? '∞' : `${formatNumber(row.stock_remaining)} / ${formatNumber(row.stock_total ?? 0)}` }}
                  </TableCell>
                  <TableCell :class="COL.text.cls"><TruncatedText :text="row.models.map(m => m.name).join(', ') || EMPTY_VALUE" /></TableCell>
                  <TableCell :class="COL.badge.cls">
                    <StatusSwitchCell
                      :active="row.is_enabled"
                      :disabled="isRowBusy('items', row.id)"
                      :label="row.title || row.code"
                      :testid="`item-enabled-${row.id}`"
                      @update:active="(v: boolean) => toggleEnabled('items', row.id, v, () => itemsHandle.run())"
                    />
                  </TableCell>
                  <TableCell :class="COL.action.cls">
                    <RowActions :items="[
                      { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEditItem(row) },
                      { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteItem(row) },
                    ]"
/>
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              v-if="items.length"
              class="mt-4"
              :page="itemPage"
              :page-size="ui.listPageSize"
              :total="itemsTotal"
              @update:page="(p: number) => { itemPage = p; void itemsHandle.run() }"
            />
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.itemsEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>

      <TabsContent value="gates">
        <Card>
          <CardHeader>
            <CardAction>
              <Button @click="openCreateGate">
                <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                {{ t('marketing.newGate') }}
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            <FilterBar>
              <SearchInput v-model="gateQuery" :placeholder="t('common.search')" testid="marketing-gates-search" />
            </FilterBar>
            <BatchToolbar
              :count="gateBatch.count.value"
              :busy="batchBusy"
              @action="gateBatchAction"
              @clear="gateBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="gatesHandle.phase.value === 'loading'"
              bare
              :rows="6"
              :toolbar="false"
              :pager="false"
            />
            <StackTable v-else-if="gates.length" :caption="t('marketing.gatesTitle')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.check.cls">
                    <Checkbox
                      :model-value="gateBatch.allSelected.value"
                      :indeterminate="gateBatch.someSelected.value"
                      :aria-label="t('batch.selectAll')"
                      @update:model-value="() => gateBatch.toggleAll()"
                    />
                  </TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colCode') }}</TableHead>
                  <TableHead :class="COL.text.cls">{{ t('marketing.colTitle') }}</TableHead>
                  <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colConditions') }}</TableHead>
                  <TableHead :class="COL.badge.cls">{{ t('marketing.colEnabled') }}</TableHead>
                  <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow v-for="row in gates" :key="row.id" v-memo="[row, gateBatch.selected.value.has(row.id), rowBusy]">
                  <TableCell :class="COL.check.cls">
                    <Checkbox
                      :model-value="gateBatch.isSelected(row.id)"
                      :aria-label="row.code"
                      @update:model-value="() => gateBatch.toggle(row.id)"
                    />
                  </TableCell>
                  <TableCell :class="COL.name.cls"><TruncatedText :text="row.code" /></TableCell>
                  <TableCell :class="COL.text.cls"><TruncatedText :text="row.title || row.code" /></TableCell>
                  <TableCell :class="COL.text.cls">
                    <div class="flex min-w-0 flex-col">
                      <TruncatedText :text="gateConditionText(row.kind, row.params)" />
                      <TruncatedText v-if="row.description" :text="row.description" class="text-xs text-muted-foreground" />
                    </div>
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <StatusSwitchCell
                      :active="row.is_enabled"
                      :disabled="isRowBusy('gates', row.id)"
                      :label="row.title || row.code"
                      :testid="`gate-enabled-${row.id}`"
                      @update:active="(v: boolean) => toggleEnabled('gates', row.id, v, () => gatesHandle.run())"
                    />
                  </TableCell>
                  <TableCell :class="COL.action.cls">
                    <RowActions :items="[
                      { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEditGate(row) },
                      { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteGate(row) },
                    ]"
/>
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              v-if="gates.length"
              class="mt-4"
              :page="gatePage"
              :page-size="ui.listPageSize"
              :total="gatesTotal"
              @update:page="(p: number) => { gatePage = p; void gatesHandle.run() }"
            />
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.gatesEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>

      <TabsContent value="drops">
        <Card>
          <CardHeader>
            <CardAction>
              <Button @click="openCreateDrop">
                <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                {{ t('marketing.newDrop') }}
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            <FilterBar>
              <SearchInput v-model="dropQuery" :placeholder="t('common.search')" testid="marketing-drops-search" />
            </FilterBar>
            <BatchToolbar
              :count="dropBatch.count.value"
              :busy="batchBusy"
              @action="dropBatchAction"
              @clear="dropBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="dropsHandle.phase.value === 'loading'"
              bare
              :rows="6"
              :toolbar="false"
              :pager="false"
            />
            <StackTable v-else-if="drops.length" :caption="t('marketing.dropsTitle')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.check.cls">
                    <Checkbox
                      :model-value="dropBatch.allSelected.value"
                      :indeterminate="dropBatch.someSelected.value"
                      :aria-label="t('batch.selectAll')"
                      @update:model-value="() => dropBatch.toggleAll()"
                    />
                  </TableHead>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colTitle') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colRewards') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colGates') }}</TableHead>
                    <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('marketing.colWindow') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">{{ t('marketing.colLimits') }}</TableHead>
                  <TableHead :class="COL.badge.cls">{{ t('marketing.colEnabled') }}</TableHead>
                  <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow v-for="row in drops" :key="row.id" v-memo="[row, dropBatch.selected.value.has(row.id), rowBusy]">
                  <TableCell :class="COL.check.cls">
                    <Checkbox
                      :model-value="dropBatch.isSelected(row.id)"
                      :aria-label="row.code"
                      @update:model-value="() => dropBatch.toggle(row.id)"
                    />
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <div class="flex min-w-0 flex-col">
                      <TruncatedText :text="row.title || row.code" class="text-sm font-medium" />
                      <span class="truncate text-xs text-muted-foreground">{{ row.code }}</span>
                    </div>
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <div v-if="row.items.length" class="flex flex-wrap items-center gap-1">
                      <Badge variant="secondary" class="text-2xs">{{ row.items.length }}</Badge>
                      <span class="text-xs tabular-nums">
                        {{ formatNumber(row.items.reduce((n, i) => n + i.tokens, 0)) }} Token
                      </span>
                    </div>
                    <span v-else>{{ EMPTY_VALUE }}</span>
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <div v-if="row.gates.length" class="flex flex-wrap items-center gap-1">
                      <Badge variant="secondary" class="text-2xs">{{ row.gates.length }}</Badge>
                      <Badge v-for="g in row.gates.slice(0, 2)" :key="g.id" variant="outline" class="max-w-40 truncate text-2xs">
                        {{ g.title || g.code }}
                      </Badge>
                      <Badge v-if="row.gates.length > 2" variant="outline" class="text-2xs">+{{ row.gates.length - 2 }}</Badge>
                    </div>
                    <span v-else>{{ EMPTY_VALUE }}</span>
                  </TableCell>
                  <TableCell :class="COL.datetime.cls">
                    <div class="flex flex-col gap-1">
                      <span class="whitespace-nowrap">{{ windowText(row.starts_at, row.ends_at) }}</span>
                      <Badge variant="outline" class="w-fit text-2xs">{{ t(WINDOW_KEY[windowState(row.starts_at, row.ends_at)]) }}</Badge>
                    </div>
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <div class="flex flex-wrap gap-1">
                      <Badge variant="outline" class="text-2xs">{{ t('marketing.colDailyLimit') }} {{ row.daily_limit ? formatNumber(row.daily_limit) : '∞' }}</Badge>
                      <Badge variant="outline" class="text-2xs">{{ t('marketing.colTotalLimit') }} {{ formatLimit(row.total_limit) }}</Badge>
                      <Badge variant="outline" class="text-2xs">{{ t('marketing.colPerUserLimit') }} {{ formatLimit(row.per_user_limit) }}</Badge>
                      <Badge variant="outline" class="text-2xs">{{ t('marketing.colClaimed') }} {{ formatNumber(row.claimed_total) }}</Badge>
                    </div>
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <StatusSwitchCell
                      :active="row.is_enabled"
                      :disabled="isRowBusy('drops', row.id)"
                      :label="row.title || row.code"
                      :testid="`drop-enabled-${row.id}`"
                      @update:active="(v: boolean) => toggleEnabled('drops', row.id, v, () => dropsHandle.run())"
                    />
                  </TableCell>
                  <TableCell :class="COL.action.cls">
                    <RowActions :items="[
                      { key: 'detail', label: t('marketing.detail'), icon: Eye, onSelect: () => openRowDetail('drop', row) },
                      { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEditDrop(row) },
                      { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteDrop(row) },
                    ]"
/>
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.dropsEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <PagerBar
              v-if="dropsTotal > ui.listPageSize"
              class="mt-4"
              :page="dropPage"
              :page-size="ui.listPageSize"
              :total="dropsTotal"
              @update:page="(p: number) => { dropPage = p; void dropsHandle.run() }"
            />
          </CardContent>
        </Card>
      </TabsContent>

      <TabsContent value="claims">
        <Card>
          <CardHeader>
          </CardHeader>
          <CardContent>
            <TablePanelSkeleton
              v-if="claimsHandle.phase.value === 'loading'"
              bare
              :rows="6"
              :toolbar="false"
              :pager="false"
            />
            <template v-else-if="claims.length">
              <StackTable :caption="t('marketing.claimsTitle')">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colUser') }}</TableHead>
                    <TableHead :class="COL.text.cls">{{ t('marketing.colSource') }}</TableHead>
                    <TableHead :class="COL.text.cls">{{ t('marketing.colEvidence') }}</TableHead>
                    <TableHead :class="COL.datetime.cls">{{ t('marketing.colClaimedAt') }}</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="row in claims" :key="row.claim_uid">
                    <TableCell :class="COL.name.cls"><TruncatedText :text="row.username || row.user_id" /></TableCell>
                    <TableCell :class="COL.text.cls">
                      <TruncatedText :text="`${tKey(`marketing.tab${row.source_kind === 'drop' ? 'Drops' : 'Tasks'}`)} / ${row.source_title || row.source_code || EMPTY_VALUE}`" />
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <TruncatedText :text="claimEvidenceText(row.evidence)" />
                    </TableCell>
                    <TableCell :class="COL.datetime.cls">{{ formatDateTime(row.claimed_at) }}</TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
              <PagerBar
                class="mt-4"
                :page="claimPage"
                :page-size="ui.listPageSize"
                :total="claimsTotal"
                @update:page="(p: number) => { claimPage = p; void claimsHandle.run() }"
              />
            </template>
            <Empty v-else class="py-10">
              <EmptyHeader><EmptyTitle>{{ t('marketing.claimsEmpty') }}</EmptyTitle></EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>

      <TabsContent value="cards">
        <Card>
          <CardHeader>
          </CardHeader>
          <CardContent>
            <TablePanelSkeleton
              v-if="adminCardsHandle.phase.value === 'loading'"
              bare
              :rows="6"
              :toolbar="false"
              :pager="false"
            />
            <template v-else-if="adminCards.length">
              <QuotaCardsTable :rows="adminCards" show-user @select="openCard" />
              <PagerBar
                class="mt-4"
                :page="cardPage"
                :page-size="ui.listPageSize"
                :total="adminCardsTotal"
                @update:page="(p: number) => { cardPage = p; void adminCardsHandle.run() }"
              />
            </template>
            <Empty v-else class="py-10">
              <EmptyHeader><EmptyTitle>{{ t('marketing.cardsEmpty') }}</EmptyTitle></EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>
    </Tabs>

    <!-- 任务编辑 -->
    <Dialog v-model:open="taskOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ taskEditing ? t('marketing.editTask') : t('marketing.newTask') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4 @min-stack:grid-cols-2">
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="task-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="task-title" v-model="taskForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="task-desc">{{ t('marketing.colDescription') }}</FieldLabel>
            <Input id="task-desc" v-model="taskForm.description" :placeholder="t('marketing.descriptionPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="task-gates">{{ t('marketing.colGates') }}</FieldLabel>
            <MultiSelectCombobox
              id="task-gates"
              v-model="taskForm.gateIds"
              :options="gateOptions.map(o => o.value)"
              :option-labels="gateLabels"
              :label="t('marketing.colGates')"
              :placeholder="t('marketing.selectGates')"
            />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-start">{{ t('marketing.startsAt') }}</FieldLabel>
            <DatePicker id="task-start" v-model="taskForm.startsAt" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-end">{{ t('marketing.endsAt') }}</FieldLabel>
            <DatePicker id="task-end" v-model="taskForm.endsAt" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-daily">{{ t('marketing.colDailyLimit') }}</FieldLabel>
            <NumberInput id="task-daily" v-model="taskForm.dailyLimit" :min="0" :placeholder="t('marketing.dailyLimitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-total">{{ t('marketing.colTotalLimit') }}</FieldLabel>
            <NumberInput id="task-total" v-model="taskForm.totalLimit" :min="1" :placeholder="t('marketing.limitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-per-user">{{ t('marketing.colPerUserLimit') }}</FieldLabel>
            <NumberInput id="task-per-user" v-model="taskForm.perUserLimit" :min="1" :placeholder="t('marketing.limitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-items">{{ t('marketing.colRewards') }}</FieldLabel>
            <MultiSelectCombobox
              id="task-items"
              v-model="taskForm.itemIds"
              :options="itemOptions.map(o => o.value)"
              :option-labels="itemLabels"
              :label="t('marketing.colRewards')"
              :placeholder="t('marketing.selectRewards')"
            />
          </div>
          <div class="flex items-center justify-between @min-stack:col-span-2">
            <FieldLabel for="task-enabled">{{ t('marketing.colEnabled') }}</FieldLabel>
            <Switch id="task-enabled" v-model="taskForm.isEnabled" :aria-label="t('marketing.colEnabled')" />
          </div>
        </div>
        <p v-if="taskError" class="text-sm text-destructive" role="alert" data-testid="task-save-error">
          {{ taskError.param ? `${taskError.param}: ` : '' }}{{ taskError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="taskOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="taskSaving" @click="saveTask">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 奖励编辑 -->
    <Dialog v-model:open="itemOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ itemEditing ? t('marketing.editItem') : t('marketing.newItem') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4 @min-stack:grid-cols-2">
          <div class="flex flex-col gap-2">
            <FieldLabel for="item-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="item-title" v-model="itemForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="item-tokens">{{ t('marketing.colTokens') }}</FieldLabel>
            <NumberInput id="item-tokens" v-model="itemForm.tokens" :min="1" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="item-days">{{ t('marketing.colDays') }}</FieldLabel>
            <NumberInput id="item-days" v-model="itemForm.validDays" :min="0" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="item-stock">{{ t('marketing.colStock') }}</FieldLabel>
            <NumberInput id="item-stock" v-model="itemForm.stockTotal" :min="0" :placeholder="t('marketing.dailyLimitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="item-models">{{ t('marketing.colModels') }}</FieldLabel>
            <MultiSelectCombobox
              id="item-models"
              v-model="itemForm.modelIds"
              :options="modelValueOptions.map(o => o.value)"
              :option-labels="modelLabels"
              :label="t('marketing.colModels')"
              :placeholder="t('marketing.selectModels')"
            />
          </div>
          <div class="flex items-center justify-between @min-stack:col-span-2">
            <FieldLabel for="item-enabled">{{ t('marketing.colEnabled') }}</FieldLabel>
            <Switch id="item-enabled" v-model="itemForm.isEnabled" :aria-label="t('marketing.colEnabled')" />
          </div>
        </div>
        <p v-if="itemError" class="text-sm text-destructive" role="alert" data-testid="item-save-error">
          {{ itemError.param ? `${itemError.param}: ` : '' }}{{ itemError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="itemOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="itemSaving" @click="saveItem">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 门槛编辑 -->
    <Dialog v-model:open="gateOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ gateEditing ? t('marketing.editGate') : t('marketing.newGate') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4">
          <div class="flex flex-col gap-2">
            <FieldLabel for="gate-title">{{ t('marketing.gateTitle') }}</FieldLabel>
            <Input id="gate-title" v-model="gateForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="gate-desc">{{ t('marketing.gateDescription') }}</FieldLabel>
            <Textarea
              id="gate-desc"
              v-model="gateForm.description"
              rows="3"
              :placeholder="t('marketing.gateDescriptionPlaceholder')"
            />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="gate-conditions">{{ t('marketing.colConditions') }}</FieldLabel>
            <div id="gate-conditions">
              <MarketingConditionEditor
                v-model="gateForm.condition"
                :drivers="conditionDrivers"
                :providers="providerOptions"
                :clients="clientOptions"
                :instances="instanceOptions"
                :models="modelValueOptions"
                :add-label="t('marketing.addCondition')"
              />
            </div>
          </div>
          <div class="flex items-center justify-between">
            <FieldLabel for="gate-enabled">{{ t('marketing.colEnabled') }}</FieldLabel>
            <Switch id="gate-enabled" v-model="gateForm.isEnabled" :aria-label="t('marketing.colEnabled')" />
          </div>
        </div>
        <p v-if="gateError" class="text-sm text-destructive" role="alert" data-testid="gate-save-error">
          {{ gateError.param ? `${gateError.param}: ` : '' }}{{ gateError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="gateOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="gateSaving" @click="saveGate">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 投放编辑 -->
    <Dialog v-model:open="dropOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ dropEditing ? t('marketing.editDrop') : t('marketing.newDrop') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4 @min-stack:grid-cols-2">
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="drop-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="drop-title" v-model="dropForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="drop-desc">{{ t('marketing.colDescription') }}</FieldLabel>
            <Input id="drop-desc" v-model="dropForm.description" :placeholder="t('marketing.descriptionPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="drop-start">{{ t('marketing.startsAt') }}</FieldLabel>
            <DatePicker id="drop-start" v-model="dropForm.startsAt" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="drop-end">{{ t('marketing.endsAt') }}</FieldLabel>
            <DatePicker id="drop-end" v-model="dropForm.endsAt" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="drop-daily">{{ t('marketing.colDailyLimit') }}</FieldLabel>
            <NumberInput id="drop-daily" v-model="dropForm.dailyLimit" :min="0" :placeholder="t('marketing.dailyLimitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="drop-total">{{ t('marketing.colTotalLimit') }}</FieldLabel>
            <NumberInput id="drop-total" v-model="dropForm.totalLimit" :min="1" :placeholder="t('marketing.limitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="drop-per-user">{{ t('marketing.colPerUserLimit') }}</FieldLabel>
            <NumberInput id="drop-per-user" v-model="dropForm.perUserLimit" :min="1" :placeholder="t('marketing.limitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="drop-items">{{ t('marketing.colRewards') }}</FieldLabel>
            <MultiSelectCombobox
              id="drop-items"
              v-model="dropForm.itemIds"
              :options="itemOptions.map(o => o.value)"
              :option-labels="itemLabels"
              :label="t('marketing.colRewards')"
              :placeholder="t('marketing.selectRewards')"
            />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="drop-gates">{{ t('marketing.colGates') }}</FieldLabel>
            <MultiSelectCombobox
              id="drop-gates"
              v-model="dropForm.gateIds"
              :options="gateOptions.map(o => o.value)"
              :option-labels="gateLabels"
              :label="t('marketing.colGates')"
              :placeholder="t('marketing.selectGates')"
            />
          </div>
          <div class="flex items-center justify-between @min-stack:col-span-2">
            <FieldLabel for="drop-enabled">{{ t('marketing.colEnabled') }}</FieldLabel>
            <Switch id="drop-enabled" v-model="dropForm.isEnabled" :aria-label="t('marketing.colEnabled')" />
          </div>
        </div>
        <p v-if="dropError" class="text-sm text-destructive" role="alert" data-testid="drop-save-error">
          {{ dropError.param ? `${dropError.param}: ` : '' }}{{ dropError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="dropOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="dropSaving" @click="saveDrop">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="rowDetailOpen">
      <DialogContent :class="DIALOG_WIDTH['3xl']">
        <DialogHeader>
          <DialogTitle>{{ rowDetailKind === 'task' ? t('marketing.tasksTitle') : t('marketing.dropsTitle') }} · {{ t('marketing.detail') }}</DialogTitle>
        </DialogHeader>
        <div v-if="rowDetail" class="flex flex-col gap-4 text-sm">
          <div class="flex flex-col gap-2">
            <KvRow :label="t('marketing.colTitle')">{{ rowDetail.title || EMPTY_VALUE }}</KvRow>
            <KvRow :label="t('marketing.colCode')">{{ rowDetail.code }}</KvRow>
            <KvRow :label="t('marketing.colUpdated')">{{ formatDateTime(rowDetail.updated_at) }}</KvRow>
            <KvRow :label="t('marketing.colDescription')">{{ rowDetail.description || EMPTY_VALUE }}</KvRow>
            <KvRow :label="t('marketing.colWindow')">
              {{ windowText(rowDetail.starts_at, rowDetail.ends_at) }}
              <Badge variant="outline" class="ml-2">{{ t(WINDOW_KEY[windowState(rowDetail.starts_at, rowDetail.ends_at)]) }}</Badge>
            </KvRow>
            <KvRow :label="t('marketing.colDailyLimit')">
              {{ rowDetail.daily_limit ? formatNumber(rowDetail.daily_limit) : t('marketing.dailyLimitPlaceholder') }}
            </KvRow>
            <KvRow :label="t('marketing.colTotalLimit')">
              {{ formatNumber(rowDetail.claimed_total) }} / {{ formatLimit(rowDetail.total_limit) }}
            </KvRow>
            <KvRow :label="t('marketing.colPerUserLimit')">{{ formatLimit(rowDetail.per_user_limit) }}</KvRow>
          </div>
          <div class="flex flex-col gap-2">
            <div class="text-sm font-medium">{{ t('marketing.colGates') }}</div>
            <div v-if="!rowDetail.gates.length" class="text-muted-foreground">{{ EMPTY_VALUE }}</div>
            <div
              v-for="gate in rowDetail.gates"
              :key="gate.id"
              class="flex flex-col gap-1 rounded-md border px-3 py-2"
            >
              <div class="flex items-center gap-2">
                <span class="font-medium">{{ gate.title || gate.code }}</span>
                <Badge :variant="gate.is_enabled ? 'default' : 'secondary'">
                  {{ gate.is_enabled ? t('marketing.enabled') : t('marketing.disabled') }}
                </Badge>
                <span class="ml-auto font-mono text-xs text-muted-foreground">{{ gate.code }}</span>
              </div>
              <span v-if="gate.description" class="text-muted-foreground">{{ gate.description }}</span>
              <span class="text-xs text-muted-foreground">{{ gateConditionText(gate.kind, gate.params) }}</span>
            </div>
          </div>
          <div class="flex flex-col gap-2">
            <div class="text-sm font-medium">{{ t('marketing.colRewards') }}</div>
            <div v-if="!rowDetail.items.length" class="text-muted-foreground">{{ EMPTY_VALUE }}</div>
            <div
              v-for="item in rowDetail.items"
              :key="item.id"
              class="flex flex-col gap-1 rounded-md border px-3 py-2"
            >
              <div class="flex items-center gap-2">
                <span class="font-medium">{{ item.title || t('marketing.unnamedReward') }}</span>
                <span class="ml-auto font-mono text-xs text-muted-foreground">{{ item.code }}</span>
              </div>
              <span class="text-xs text-muted-foreground">{{ rewardFacts(item) }}</span>
              <span class="text-xs text-muted-foreground">{{ t('marketing.colModels') }}: {{ itemModelsText(item) }}</span>
            </div>
          </div>
        </div>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="detailOpen">
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{{ t('rewards.detail.title') }}</DialogTitle>
        </DialogHeader>
        <div v-if="detailCard" class="flex flex-col gap-2 text-sm">
          <KvRow :label="t('marketing.colUser')">{{ detailCard.username || detailCard.user_id || EMPTY_VALUE }}</KvRow>
          <KvRow :label="t('rewards.cards.colUsage')">
            {{ formatNumber(detailCard.tokens_used) }} / {{ formatNumber(detailCard.tokens_total) }}
          </KvRow>
          <KvRow :label="t('rewards.cards.colExpiry')">
            {{ detailCard.expires_at ? formatDateTime(detailCard.expires_at) : t('rewards.cards.noExpiry') }}
          </KvRow>
        </div>
      </DialogContent>
    </Dialog>
  </div>
</template>
