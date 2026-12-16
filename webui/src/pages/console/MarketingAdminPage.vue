<script setup lang="ts">
/**
 * Marketing management: gifts, tasks, activities and gift codes.
 *
 * Four abstractions:
 *  * gift = the single deliverable (balance or token quota card);
 *  * task = one condition driver + params, reused by many activities;
 *  * activity = one gift + N tasks + window/limits/popup;
 *  * gift code = a batch that grants one gift when redeemed.
 */
import { ListTree, Pencil, Plus, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, nextTick, reactive, ref, watch } from 'vue'
import {
  apiErrorMessage,
  clientWhitelistApi,
  providerInstancesApi,
  rewardsApi,
  type GiftCodeBatchDto,
  type GiftCodeClaimDto,
  type GiftCodeItemDto,
  type GiftDto,
  type GiftKind,
  type GiftWriteBody,
  type MarketingActivityAdminDto,
  type MarketingActivityWriteBody,
  type MarketingDriverManifestDto,
  type MarketingTaskDto,
  type MarketingTaskWriteBody,
  type RewardConditionWriteDto,
} from '@/api'
import { hasMsg, t, type MessageKey } from '@/locales'
import {
  conditionSummary,
  rewardErrorDetail,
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
import { formatNumber, formatUsd } from '@/lib/money'
import { usePublicConfigStore } from '@/stores/public-config'
import { useUiStore } from '@/stores/ui'
import {
  BatchToolbar,
  BatchRowCheckbox,
  DatePicker,
  FilterBar,
  FilterSelect,
  KeyPlaintextDialog,
  MarketingConditionEditor,
  MultiSelectCombobox,
  NumberInput,
  PagerBar,
  SearchInput,
  PageHeader,
  RowActions,
  StackTable,
  StatusSwitchCell,
  TablePanelSkeleton,
  TruncatedText,
} from '@/lib/components'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'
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
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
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

const TABS = ['gifts', 'tasks', 'activities', 'codes'] as const
const { tab } = useTabView<string>(TABS, 'activities', 'tab')

// ─── Shared option sources ──────────────────────────────────────────────────
const driversHandle = useAsyncData(signal => rewardsApi.conditionDrivers(signal))
const conditionDrivers = computed<MarketingDriverManifestDto[]>(() => driversHandle.data.value ?? [])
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
const modelLabels = computed(() => Object.fromEntries(modelValueOptions.value.map(o => [o.value, o.label])))
const sources = computed<MarketingSources>(() => ({
  providers: providerOptions.value,
  clients: clientOptions.value,
  instances: instanceOptions.value,
  models: modelValueOptions.value,
}))

const giftOptionsHandle = useAsyncData(signal => rewardsApi.adminGifts(1, 200, signal), { arrayKey: 'data', immediate: false })
const giftOptions = computed(() => giftOptionsHandle.data.value?.data ?? [])
const taskOptionsHandle = useAsyncData(signal => rewardsApi.adminTasks(1, 200, signal), { arrayKey: 'data', immediate: false })
const taskOptions = computed(() => taskOptionsHandle.data.value?.data ?? [])

const giftSelectOptions = computed(() => giftOptions.value
  .filter(g => g.is_enabled && g.kind !== 'subscription')
  .map(g => ({ value: String(g.id), label: g.title || g.code })))
const giftLabels = computed(() => Object.fromEntries(giftSelectOptions.value.map(o => [o.value, o.label])))
const giftFilterOptions = computed(() => [
  { value: 'all', label: t('marketing.filterAll') },
  ...giftSelectOptions.value,
])
const taskSelectOptions = computed(() => taskOptions.value
  .filter(x => x.is_enabled)
  .map(x => ({ value: String(x.id), label: x.title || x.code })))
const taskLabels = computed(() => Object.fromEntries(taskSelectOptions.value.map(o => [o.value, o.label])))
const driverFilterOptions = computed(() => [
  { value: 'all', label: t('marketing.filterAll') },
  ...conditionDrivers.value.map(d => ({ value: d.kind, label: tKey(d.label_key) })),
])
const kindFilterOptions = computed(() => [
  { value: 'all', label: t('marketing.filterAll') },
  { value: 'balance', label: t('marketing.kindBalance') },
  { value: 'tokens', label: t('marketing.kindTokens') },
  { value: 'subscription', label: t('marketing.kindSubscription') },
])
const codeStateOptions = computed(() => [
  { value: 'all', label: t('marketing.filterAll') },
  { value: 'active', label: t('marketing.enabled') },
  { value: 'inactive', label: t('marketing.disabled') },
])

function tKey(key: string): string {
  return hasMsg(key) ? t(key as MessageKey) : key
}

function giftKindText(kind: GiftKind): string {
  if (kind === 'balance') return t('marketing.kindBalance')
  if (kind === 'tokens') return t('marketing.kindTokens')
  return t('marketing.kindSubscription')
}

function giftValueText(gift: GiftDto | null): string {
  if (!gift) return EMPTY_VALUE
  if (gift.kind === 'balance') return formatUsd((gift.amount_micros ?? 0) / 1_000_000)
  if (gift.kind === 'tokens') return `${formatNumber(gift.tokens ?? 0)} Token`
  return t('marketing.kindSubscriptionSoon')
}

function giftsOf(row: { gift?: GiftDto | null, gifts?: GiftDto[] }): GiftDto[] {
  if (row.gifts?.length) return row.gifts
  return row.gift ? [row.gift] : []
}

function giftsTitle(row: { gift?: GiftDto | null, gifts?: GiftDto[] }): string {
  return giftsOf(row).map(g => g.title || g.code).join('、')
}

function giftsValueText(row: { gift?: GiftDto | null, gifts?: GiftDto[] }): string {
  const gifts = giftsOf(row)
  if (gifts.length === 1) return giftValueText(gifts[0] ?? null)
  return gifts.length > 1 ? t('rewards.giftCount', { n: gifts.length }) : EMPTY_VALUE
}

function giftDaysText(gift: GiftDto | null): string {
  if (!gift || gift.valid_days <= 0) return t('rewards.rewardNoExpiry')
  return t('rewards.rewardDays', { days: String(gift.valid_days) })
}

function modelsText(gift: GiftDto | null): string {
  return (gift?.models ?? []).map(m => m.name).join(', ') || EMPTY_VALUE
}

function taskSummary(task: MarketingTaskDto): string {
  return conditionSummary({ driver: task.kind, params: task.params }, conditionDrivers.value, sources.value)
}

/** A task driver's label lives under `marketing.driver.*` or `marketing.gate.*`. */
function taskKindText(kind: string): string {
  const driver = `marketing.driver.${kind}`
  if (hasMsg(driver)) return t(driver as MessageKey)
  const gate = `marketing.gate.${kind}`
  if (hasMsg(gate)) return t(gate as MessageKey)
  return kind
}

function formatLimit(value: number | null): string {
  return value === null ? t('marketing.limitUnlimited') : formatNumber(value)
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

type FormKind = 'gift' | 'task' | 'activity' | 'code'
const FIELD_IDS: Record<FormKind, Record<string, string>> = {
  gift: { title: 'gift-title', amount_micros: 'gift-amount', tokens: 'gift-tokens', model_ids: 'gift-models' },
  task: { title: 'task-title', kind: 'task-condition', params: 'task-condition' },
  activity: { title: 'activity-title', gift_id: 'activity-gift', task_ids: 'activity-tasks' },
  code: { gift_id: 'code-gift', quantity: 'code-quantity' },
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

// ─── Gifts ──────────────────────────────────────────────────────────────────
const giftPage = ref(1)
const giftQuery = ref('')
const giftKindFilter = ref('all')
const giftKindParam = computed(() => giftKindFilter.value === 'all' ? undefined : giftKindFilter.value)
const giftsHandle = useAsyncData(
  signal => rewardsApi.adminGifts(giftPage.value, ui.listPageSize, signal, giftQuery.value.trim() || undefined, giftKindParam.value),
  { arrayKey: 'data', queryKey: ['marketing', 'gifts', giftPage.value, ui.listPageSize, giftQuery.value, giftKindFilter.value], immediate: false },
)
const gifts = computed(() => giftsHandle.data.value?.data ?? [])
const giftsTotal = computed(() => giftsHandle.data.value?.total ?? 0)
const giftSearch = useTimeoutFn(() => { giftPage.value = 1; void giftsHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(giftQuery, () => giftSearch.start())
watch(giftKindFilter, () => { giftPage.value = 1; void giftsHandle.run() })

const giftBatch = useBatchSelection(() => gifts.value.map(g => g.id))
const giftOpen = ref(false)
const giftEditing = ref<GiftDto | null>(null)
const giftSaving = ref(false)
const giftError = ref<RewardErrorDetail | null>(null)
const giftForm = reactive({
  kind: 'balance' as GiftKind,
  title: '',
  description: '',
  amountUsd: undefined as number | undefined,
  tokens: undefined as number | undefined,
  validDays: 30,
  isEnabled: true,
  modelIds: [] as string[],
})

function openCreateGift() {
  giftEditing.value = null
  giftError.value = null
  Object.assign(giftForm, {
    kind: 'balance',
    title: '',
    description: '',
    amountUsd: 10,
    tokens: undefined,
    validDays: 30,
    isEnabled: true,
    modelIds: [],
  })
  giftOpen.value = true
}

function openEditGift(row: GiftDto) {
  giftEditing.value = row
  giftError.value = null
  Object.assign(giftForm, {
    kind: row.kind,
    title: row.title,
    description: row.description,
    amountUsd: row.amount_micros === null ? undefined : row.amount_micros / 1_000_000,
    tokens: row.tokens ?? undefined,
    validDays: row.valid_days,
    isEnabled: row.is_enabled,
    modelIds: row.models.map(m => String(m.id)),
  })
  giftOpen.value = true
}

async function saveGift() {
  giftError.value = null
  if (!giftForm.title.trim()) {
    giftError.value = { message: t('marketing.giftTitleRequired'), param: 'title' }
    await focusParam('gift', 'title')
    return
  }
  if (giftForm.kind === 'subscription') {
    giftError.value = { message: t('marketing.kindSubscriptionSoon'), param: null }
    return
  }
  if (giftForm.kind === 'balance' && !(giftForm.amountUsd && giftForm.amountUsd > 0)) {
    giftError.value = { message: t('marketing.giftAmountRequired'), param: 'amount_micros' }
    await focusParam('gift', 'amount_micros')
    return
  }
  if (giftForm.kind === 'tokens' && !(giftForm.tokens && giftForm.tokens > 0)) {
    giftError.value = { message: t('marketing.giftTokensRequired'), param: 'tokens' }
    await focusParam('gift', 'tokens')
    return
  }
  if (giftForm.kind === 'tokens' && giftForm.modelIds.length === 0) {
    giftError.value = { message: t('marketing.giftModelsRequired'), param: 'model_ids' }
    await focusParam('gift', 'model_ids')
    return
  }
  const body: GiftWriteBody = {
    kind: giftForm.kind,
    title: giftForm.title.trim(),
    description: giftForm.description.trim(),
    amount_micros: giftForm.kind === 'balance' ? Math.round((giftForm.amountUsd ?? 0) * 1_000_000) : null,
    tokens: giftForm.kind === 'tokens' ? (giftForm.tokens ?? null) : null,
    valid_days: giftForm.validDays,
    is_enabled: giftForm.isEnabled,
    model_ids: giftForm.kind === 'tokens' ? giftForm.modelIds.map(Number) : [],
  }
  giftSaving.value = true
  try {
    if (giftEditing.value) await rewardsApi.updateGift(giftEditing.value.id, body)
    else await rewardsApi.createGift(body)
    notifySuccess('marketing.saved')
    giftOpen.value = false
    await Promise.all([giftsHandle.run(), giftOptionsHandle.run(), activitiesHandle.run()])
  } catch (e) {
    giftError.value = saveFailure(e)
    await focusParam('gift', giftError.value.param)
  } finally {
    giftSaving.value = false
  }
}

async function deleteGift(row: GiftDto) {
  const ok = await ask({
    title: t('marketing.deleteGiftTitle'),
    body: t('marketing.deleteGiftBody', { code: row.code }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteGift(row.id)
    notifySuccess('marketing.deleted')
    await Promise.all([giftsHandle.run(), giftOptionsHandle.run()])
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── Tasks ──────────────────────────────────────────────────────────────────
const taskPage = ref(1)
const taskSize = computed({
  get: () => ui.listPageSize,
  set: (v: number) => { ui.listPageSize = v; taskPage.value = 1; void tasksHandle.run() },
})
const taskQuery = ref('')
const taskKindFilter = ref('all')
const taskKindParam = computed(() => taskKindFilter.value === 'all' ? undefined : taskKindFilter.value)
const tasksHandle = useAsyncData(
  signal => rewardsApi.adminTasks(taskPage.value, taskSize.value, signal, taskQuery.value.trim() || undefined, taskKindParam.value),
  { arrayKey: 'data', queryKey: ['marketing', 'tasks', taskPage.value, taskSize.value, taskQuery.value, taskKindFilter.value], immediate: false },
)
const tasks = computed(() => tasksHandle.data.value?.data ?? [])
const tasksTotal = computed(() => tasksHandle.data.value?.total ?? 0)
const taskSearch = useTimeoutFn(() => { taskPage.value = 1; void tasksHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(taskQuery, () => taskSearch.start())
watch(taskKindFilter, () => { taskPage.value = 1; void tasksHandle.run() })

const taskBatch = useBatchSelection(() => tasks.value.map(x => x.id))
const taskOpen = ref(false)
const taskEditing = ref<MarketingTaskDto | null>(null)
const taskSaving = ref(false)
const taskError = ref<RewardErrorDetail | null>(null)
const taskForm = reactive({
  condition: null as RewardConditionWriteDto | null,
  title: '',
  description: '',
  isEnabled: true,
})

function openCreateTask() {
  taskEditing.value = null
  taskError.value = null
  Object.assign(taskForm, { condition: null, title: '', description: '', isEnabled: true })
  taskOpen.value = true
}

function openEditTask(row: MarketingTaskDto) {
  taskEditing.value = row
  taskError.value = null
  Object.assign(taskForm, {
    condition: { driver: row.kind, params: { ...row.params } },
    title: row.title,
    description: row.description,
    isEnabled: row.is_enabled,
  })
  taskOpen.value = true
}

async function saveTask() {
  taskError.value = null
  if (!taskForm.title.trim()) {
    taskError.value = { message: t('marketing.itemTitleRequired'), param: 'title' }
    await focusParam('task', 'title')
    return
  }
  if (!taskForm.condition) {
    taskError.value = { message: t('marketing.taskConditionRequired'), param: 'params' }
    await focusParam('task', 'params')
    return
  }
  const body: MarketingTaskWriteBody = {
    kind: taskForm.condition.driver,
    params: taskForm.condition.params,
    title: taskForm.title.trim(),
    description: taskForm.description.trim(),
    is_enabled: taskForm.isEnabled,
  }
  taskSaving.value = true
  try {
    if (taskEditing.value) await rewardsApi.updateTask(taskEditing.value.id, body)
    else await rewardsApi.createTask(body)
    notifySuccess('marketing.saved')
    taskOpen.value = false
    await Promise.all([tasksHandle.run(), taskOptionsHandle.run(), activitiesHandle.run()])
  } catch (e) {
    taskError.value = saveFailure(e)
    await focusParam('task', taskError.value.param)
  } finally {
    taskSaving.value = false
  }
}

async function deleteTask(row: MarketingTaskDto) {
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
    await Promise.all([tasksHandle.run(), taskOptionsHandle.run()])
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── Activities ─────────────────────────────────────────────────────────────
const activityPage = ref(1)
const activityQuery = ref('')
const activityGiftFilter = ref('all')
const activityGiftParam = computed(() => activityGiftFilter.value === 'all' ? undefined : Number(activityGiftFilter.value))
const activitiesHandle = useAsyncData(
  signal => rewardsApi.adminActivities(activityPage.value, ui.listPageSize, signal, activityQuery.value.trim() || undefined, activityGiftParam.value),
  { arrayKey: 'data', queryKey: ['marketing', 'activities', activityPage.value, ui.listPageSize, activityQuery.value, activityGiftFilter.value], immediate: false },
)
const activities = computed(() => activitiesHandle.data.value?.data ?? [])
const activitiesTotal = computed(() => activitiesHandle.data.value?.total ?? 0)
const activitySearch = useTimeoutFn(() => { activityPage.value = 1; void activitiesHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(activityQuery, () => activitySearch.start())
watch(activityGiftFilter, () => { activityPage.value = 1; void activitiesHandle.run() })

const activityBatch = useBatchSelection(() => activities.value.map(a => a.id))
const activityOpen = ref(false)
const activityEditing = ref<MarketingActivityAdminDto | null>(null)
const activitySaving = ref(false)
const activityError = ref<RewardErrorDetail | null>(null)
const activityForm = reactive({
  title: '',
  description: '',
  giftIds: [] as string[],
  taskIds: [] as string[],
  startsAt: null as string | null,
  endsAt: null as string | null,
  dailyLimit: undefined as number | undefined,
  perUserLimit: undefined as number | undefined,
  totalLimit: undefined as number | undefined,
  popup: false,
  isEnabled: true,
})

function openCreateActivity() {
  activityEditing.value = null
  activityError.value = null
  Object.assign(activityForm, {
    title: '',
    description: '',
    giftIds: giftSelectOptions.value[0] ? [giftSelectOptions.value[0].value] : [],
    taskIds: [],
    startsAt: null,
    endsAt: null,
    dailyLimit: 1,
    perUserLimit: 1,
    totalLimit: undefined,
    popup: false,
    isEnabled: true,
  })
  activityOpen.value = true
}

function openEditActivity(row: MarketingActivityAdminDto) {
  activityEditing.value = row
  activityError.value = null
  Object.assign(activityForm, {
    title: row.title,
    description: row.description,
    giftIds: row.gift_ids.map(String),
    taskIds: row.task_ids.map(String),
    startsAt: isoToDate(row.starts_at),
    endsAt: isoToDate(row.ends_at),
    dailyLimit: row.daily_limit ?? undefined,
    perUserLimit: row.per_user_limit ?? undefined,
    totalLimit: row.total_limit ?? undefined,
    popup: row.popup,
    isEnabled: row.is_enabled,
  })
  activityOpen.value = true
}

async function saveActivity() {
  activityError.value = null
  if (!activityForm.title.trim()) {
    activityError.value = { message: t('marketing.activityTitleRequired'), param: 'title' }
    await focusParam('activity', 'title')
    return
  }
  if (!activityForm.giftIds.length) {
    activityError.value = { message: t('marketing.giftRequired'), param: 'gift_id' }
    await focusParam('activity', 'gift_id')
    return
  }
  if (!activityForm.taskIds.length) {
    activityError.value = { message: t('marketing.taskRequired'), param: 'task_ids' }
    await focusParam('activity', 'task_ids')
    return
  }
  const body: MarketingActivityWriteBody = {
    title: activityForm.title.trim(),
    description: activityForm.description.trim(),
    gift_ids: activityForm.giftIds.map(Number),
    task_ids: activityForm.taskIds.map(Number),
    starts_at: dateToStart(activityForm.startsAt),
    ends_at: dateToEnd(activityForm.endsAt),
    daily_limit: activityForm.dailyLimit ?? null,
    per_user_limit: activityForm.perUserLimit ?? null,
    total_limit: activityForm.totalLimit ?? null,
    popup: activityForm.popup,
    is_enabled: activityForm.isEnabled,
  }
  activitySaving.value = true
  try {
    if (activityEditing.value) await rewardsApi.updateActivity(activityEditing.value.id, body)
    else await rewardsApi.createActivity(body)
    notifySuccess('marketing.saved')
    activityOpen.value = false
    await activitiesHandle.run()
  } catch (e) {
    activityError.value = saveFailure(e)
    await focusParam('activity', activityError.value.param)
  } finally {
    activitySaving.value = false
  }
}

async function deleteActivity(row: MarketingActivityAdminDto) {
  const ok = await ask({
    title: t('marketing.deleteActivityTitle'),
    body: t('marketing.deleteActivityBody', { code: row.code }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteActivity(row.id)
    notifySuccess('marketing.deleted')
    await activitiesHandle.run()
  } catch (e) {
    notifyFromApiError(e)
  }
}

// ─── Gift codes ─────────────────────────────────────────────────────────────
const codePage = ref(1)
const codeQuery = ref('')
const codeStateFilter = ref('all')
const codeStateParam = computed(() => codeStateFilter.value === 'all' ? undefined : codeStateFilter.value === 'active')
const codeBatchesHandle = useAsyncData(
  signal => rewardsApi.adminCodeBatches(codePage.value, ui.listPageSize, signal, codeQuery.value.trim() || undefined, codeStateParam.value),
  { arrayKey: 'data', queryKey: ['marketing', 'codes', codePage.value, ui.listPageSize, codeQuery.value, codeStateFilter.value], immediate: false },
)
const codeBatches = computed(() => codeBatchesHandle.data.value?.data ?? [])
const codeBatchesTotal = computed(() => codeBatchesHandle.data.value?.total ?? 0)
// T3 前端收尾(2026-12-14 令③):四 Tab 懒加载——非当前 Tab 不取数
// (旧形进页 10 路并发:任一路 500 即满屏吐司)。首次进入某 Tab 才 run();
// 选项源(gift/task)随活动/任务表单 Tab 一并门控,但保存后回刷显式 run()。
const visitedTabs = new Set<string>()
watch(tab, (t) => {
  if (visitedTabs.has(t)) return
  visitedTabs.add(t)
  if (t === 'gifts') void giftsHandle.run()
  else if (t === 'tasks') { void tasksHandle.run(); void taskOptionsHandle.run() }
  else if (t === 'activities') { void activitiesHandle.run(); void giftOptionsHandle.run(); void taskOptionsHandle.run() }
  else if (t === 'codes') { void codeBatchesHandle.run(); void giftOptionsHandle.run() }
}, { immediate: true })

const codeSearch = useTimeoutFn(() => { codePage.value = 1; void codeBatchesHandle.run() }, SEARCH_DEBOUNCE_MS, { immediate: false })
watch(codeQuery, () => codeSearch.start())
watch(codeStateFilter, () => { codePage.value = 1; void codeBatchesHandle.run() })

const codeBatch = useBatchSelection(() => codeBatches.value.map(b => b.id))
const codeOpen = ref(false)
const codeSaving = ref(false)
const codeError = ref<RewardErrorDetail | null>(null)
const codeForm = reactive({
  giftIds: [] as string[],
  title: '',
  memo: '',
  quantity: 10 as number | undefined,
  expiresAt: null as string | null,
})

function openCreateCode() {
  codeError.value = null
  Object.assign(codeForm, {
    giftIds: giftSelectOptions.value[0] ? [giftSelectOptions.value[0].value] : [],
    title: '',
    memo: '',
    quantity: 10,
    expiresAt: null,
  })
  codeOpen.value = true
}

async function saveCodeBatch() {
  codeError.value = null
  if (!codeForm.giftIds.length) {
    codeError.value = { message: t('marketing.giftRequired'), param: 'gift_id' }
    await focusParam('code', 'gift_id')
    return
  }
  if (!(codeForm.quantity && codeForm.quantity > 0)) {
    codeError.value = { message: t('marketing.quantityRequired'), param: 'quantity' }
    await focusParam('code', 'quantity')
    return
  }
  const body = {
    gift_ids: codeForm.giftIds.map(Number),
    title: codeForm.title.trim(),
    memo: codeForm.memo.trim(),
    quantity: codeForm.quantity,
    expires_at: dateToEnd(codeForm.expiresAt),
  }
  codeSaving.value = true
  try {
    const out = await rewardsApi.createCodeBatch(body)
    codeOpen.value = false
    plainTitle.value = t('marketing.createdCodesTitle')
    plainValue.value = out.codes.join('\n')
    plainOpen.value = true
    await codeBatchesHandle.run()
  } catch (e) {
    codeError.value = saveFailure(e)
    await focusParam('code', codeError.value.param)
  } finally {
    codeSaving.value = false
  }
}

async function deleteCodeBatch(row: GiftCodeBatchDto) {
  const ok = await ask({
    title: t('marketing.deleteCodeTitle'),
    body: t('marketing.deleteCodeBody', { code: row.title || row.batch_uid }),
    destructive: true,
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await rewardsApi.deleteCodeBatch(row.id)
    notifySuccess('marketing.deleted')
    await codeBatchesHandle.run()
  } catch (e) {
    notifyFromApiError(e)
  }
}

// Batch detail / code items / claims.
const codeItemsOpen = ref(false)
const codeItemsBatch = ref<GiftCodeBatchDto | null>(null)
const codeItems = ref<GiftCodeItemDto[]>([])
const codeItemsTotal = ref(0)
const codeItemsPage = ref(1)
const codeItemsLoading = ref(false)

async function loadCodeItems() {
  const batch = codeItemsBatch.value
  if (!batch) return
  codeItemsLoading.value = true
  try {
    const r = await rewardsApi.codeItems(batch.id, codeItemsPage.value, 20)
    codeItems.value = r.data
    codeItemsTotal.value = r.total
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    codeItemsLoading.value = false
  }
}

function openCodeItems(row: GiftCodeBatchDto) {
  codeItemsBatch.value = row
  codeItemsPage.value = 1
  codeItemsOpen.value = true
  void loadCodeItems()
}

const plainOpen = ref(false)
const plainTitle = ref('')
const plainValue = ref<string | null>(null)

async function revealCode(item: GiftCodeItemDto) {
  plainTitle.value = t('marketing.revealTitle')
  plainValue.value = null
  plainOpen.value = true
  try {
    const out = await rewardsApi.revealCode(item.id)
    plainValue.value = out.code
  } catch (e) {
    plainOpen.value = false
    notifyFromApiError(e)
  }
}

const claimsOpen = ref(false)
const claims = ref<GiftCodeClaimDto[]>([])
const claimsTotal = ref(0)
const claimsPage = ref(1)
const claimsLoading = ref(false)
const claimsItem = ref<GiftCodeItemDto | null>(null)

async function openClaims(item: GiftCodeItemDto) {
  claimsItem.value = item
  claimsPage.value = 1
  claimsOpen.value = true
  await loadClaims()
}

async function loadClaims() {
  const item = claimsItem.value
  if (!item) return
  claimsLoading.value = true
  try {
    const r = await rewardsApi.codeClaims(item.id, claimsPage.value, ui.listPageSize)
    claims.value = r.data
    claimsTotal.value = r.total
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    claimsLoading.value = false
  }
}

// ─── Row toggles / batch ────────────────────────────────────────────────────
const batchBusy = ref(false)
const rowBusy = ref<string | null>(null)

function isRowBusy(kind: 'gifts' | 'tasks' | 'activities' | 'codes', id: number): boolean {
  return rowBusy.value === `${kind}:${id}`
}

async function toggleEnabled(
  kind: 'gifts' | 'tasks' | 'activities' | 'codes',
  id: number,
  next: boolean,
  refresh: () => Promise<void>,
): Promise<void> {
  if (rowBusy.value) return
  rowBusy.value = `${kind}:${id}`
  try {
    if (kind === 'codes') await rewardsApi.updateCodeBatch(id, next)
    else await rewardsApi.batch(kind, [id], next ? 'enable' : 'disable')
    await refresh()
  } catch (e) {
    notifyFromApiError(e)
    await refresh().catch(() => {})
  } finally {
    rowBusy.value = null
  }
}

async function runBatch(
  kind: 'gifts' | 'tasks' | 'activities',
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
    notifyBatchResult({ succeeded: r.succeeded, failed: r.failed })
    clear()
    await refresh()
    if (kind === 'gifts' || kind === 'tasks') await activitiesHandle.run()
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    batchBusy.value = false
  }
}

async function runCodeBatch(
  selected: Set<number | string>,
  clear: () => void,
  op: 'enable' | 'disable' | 'delete',
): Promise<void> {
  const ids = [...selected].map(Number)
  if (!ids.length) return
  batchBusy.value = true
  try {
    const results = await Promise.allSettled(ids.map(id =>
      op === 'delete' ? rewardsApi.deleteCodeBatch(id) : rewardsApi.updateCodeBatch(id, op === 'enable')))
    const failed = results.filter(r => r.status === 'rejected').length
    notifyBatchResult({ succeeded: results.length - failed, failed })
    clear()
    await codeBatchesHandle.run()
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    batchBusy.value = false
  }
}

const giftBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('gifts', giftBatch.selected.value, giftBatch.clear, op, () => giftsHandle.run())
const taskBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('tasks', taskBatch.selected.value, taskBatch.clear, op, () => tasksHandle.run())
const activityBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runBatch('activities', activityBatch.selected.value, activityBatch.clear, op, () => activitiesHandle.run())
const codeBatchAction = (op: 'enable' | 'disable' | 'delete') =>
  runCodeBatch(codeBatch.selected.value, codeBatch.clear, op)
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('marketing.title')" :subtitle="t('marketing.subtitle')" />

    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger class="h-9!" value="gifts">{{ t('marketing.tabGifts') }}</TabsTrigger>
        <TabsTrigger class="h-9!" value="tasks">{{ t('marketing.tabTasks') }}</TabsTrigger>
        <TabsTrigger class="h-9!" value="activities">{{ t('marketing.tabActivities') }}</TabsTrigger>
        <TabsTrigger class="h-9!" value="codes">{{ t('marketing.tabCodes') }}</TabsTrigger>
      </TabsList>

      <!-- Gifts -->
      <TabsContent value="gifts">
        <Card>
          <CardContent class="flex flex-col gap-4">
            <FilterBar>
              <FilterSelect
                width="w-full justify-between font-normal sm:w-48"
                v-model="giftKindFilter"
                :options="kindFilterOptions"
                :label="t('marketing.colKind')"
                testid="marketing-gifts-kind"
              />
              <SearchInput v-model="giftQuery" :placeholder="t('common.search')" testid="marketing-gifts-search" />
              <template #actions>
                <Button data-testid="marketing-gift-create" @click="openCreateGift">
                  <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                  {{ t('marketing.newGift') }}
                </Button>
              </template>
            </FilterBar>
            <BatchToolbar
              :count="giftBatch.count.value"
              :busy="batchBusy"
              @action="giftBatchAction"
              @clear="giftBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="giftsHandle.phase.value === 'loading'"
              bare
              :gap="4"
              :rows="ui.listPageSize"
              :toolbar="false"
            />
            <Empty v-else-if="giftsHandle.error.value" class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <template v-else-if="gifts.length">
              <StackTable :caption="t('marketing.giftsTitle')">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.check.cls">
                      <Checkbox
                        :model-value="giftBatch.allSelected.value"
                        :indeterminate="giftBatch.someSelected.value"
                        :aria-label="t('batch.selectAll')"
                        @update:model-value="() => giftBatch.toggleAll()"
                      />
                    </TableHead>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colTitle') }}</TableHead>
                    <TableHead :class="COL.badge.cls">{{ t('marketing.colKind') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colContent') }}</TableHead>
                    <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('marketing.colStatus') }}</TableHead>
                    <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="row in gifts" :key="row.id" v-memo="[row, rowBusy]">
                    <TableCell :class="COL.check.cls">
                      <BatchRowCheckbox
                        :ids="giftBatch.selected.value"
                        :id="row.id"
                        :label="row.code"
                        @toggle="giftBatch.toggle(row.id)"
                      />
                    </TableCell>
                    <TableCell :class="COL.name.cls">
                      <div class="flex min-w-0 flex-col">
                        <TruncatedText :text="row.title || t('marketing.unnamedGift')" class="text-sm font-medium" />
                        <TruncatedText :text="row.code" class="text-xs text-muted-foreground" />
                      </div>
                    </TableCell>
                    <TableCell :class="COL.badge.cls"><Badge variant="secondary">{{ giftKindText(row.kind) }}</Badge></TableCell>
                    <TableCell :class="COL.text.cls">
                      <div class="flex flex-col gap-0.5">
                        <span class="tabular-nums">{{ giftValueText(row) }}</span>
                        <span class="text-xs text-muted-foreground">
                          {{ giftDaysText(row) }} · {{ modelsText(row) }}
                        </span>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.state.cls">
                      <StatusSwitchCell
                        :active="row.is_enabled"
                        :disabled="isRowBusy('gifts', row.id)"
                        :label="row.title || row.code"
                        :testid="`gift-enabled-${row.id}`"
                        @update:active="(v: boolean) => toggleEnabled('gifts', row.id, v, () => giftsHandle.run())"
                      />
                    </TableCell>
                    <TableCell :class="COL.action.cls">
                      <RowActions :items="[
                        { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEditGift(row) },
                        { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteGift(row) },
                      ]"
/>
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
              <PagerBar
                class="mt-4"
                :page="giftPage"
                :page-size="ui.listPageSize"
                :total="giftsTotal"
                @update:page="(p: number) => { giftPage = p; void giftsHandle.run() }"
              />
            </template>
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.giftsEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>

      <!-- Tasks -->
      <TabsContent value="tasks">
        <Card>
          <CardContent class="flex flex-col gap-4">
            <FilterBar>
              <FilterSelect
                v-model="taskKindFilter"
                :options="driverFilterOptions"
                :label="t('marketing.colKind')"
                testid="marketing-tasks-kind"
              />
              <SearchInput v-model="taskQuery" :placeholder="t('common.search')" testid="marketing-tasks-search" />
              <template #actions>
                <Button data-testid="marketing-task-create" @click="openCreateTask">
                  <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                  {{ t('marketing.newTask') }}
                </Button>
              </template>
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
              :gap="4"
              :rows="ui.listPageSize"
              :toolbar="false"
            />
            <Empty v-else-if="tasksHandle.error.value" class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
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
                    <TableHead :class="COL.badge.cls">{{ t('marketing.colKind') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colCondition') }}</TableHead>
                    <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('marketing.colStatus') }}</TableHead>
                    <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="row in tasks" :key="row.id" v-memo="[row, rowBusy]">
                    <TableCell :class="COL.check.cls">
                      <BatchRowCheckbox
                        :ids="taskBatch.selected.value"
                        :id="row.id"
                        :label="row.code"
                        @toggle="taskBatch.toggle(row.id)"
                      />
                    </TableCell>
                    <TableCell :class="COL.name.cls">
                      <div class="flex min-w-0 flex-col">
                        <TruncatedText :text="row.title || row.code" class="text-sm font-medium" />
                        <TruncatedText :text="row.code" class="text-xs text-muted-foreground" />
                      </div>
                    </TableCell>
                    <TableCell :class="COL.badge.cls"><Badge variant="outline">{{ taskKindText(row.kind) }}</Badge></TableCell>
                    <TableCell :class="COL.text.cls">
                      <div class="flex min-w-0 flex-col">
                        <TruncatedText :text="taskSummary(row)" />
                        <TruncatedText v-if="row.description" :text="row.description" class="text-xs text-muted-foreground" />
                      </div>
                    </TableCell>
                    <TableCell :class="COL.state.cls">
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

      <!-- Activities -->
      <TabsContent value="activities">
        <Card>
          <CardContent class="flex flex-col gap-4">
            <FilterBar>
              <FilterSelect
                width="w-full justify-between font-normal sm:w-48"
                v-model="activityGiftFilter"
                :options="giftFilterOptions"
                :label="t('marketing.colGift')"
                testid="marketing-activities-gift"
              />
              <SearchInput v-model="activityQuery" :placeholder="t('common.search')" testid="marketing-activities-search" />
              <template #actions>
                <Button data-testid="marketing-activity-create" @click="openCreateActivity">
                  <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                  {{ t('marketing.newActivity') }}
                </Button>
              </template>
            </FilterBar>
            <BatchToolbar
              :count="activityBatch.count.value"
              :busy="batchBusy"
              @action="activityBatchAction"
              @clear="activityBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="activitiesHandle.phase.value === 'loading'"
              bare
              :gap="4"
              :rows="ui.listPageSize"
              :toolbar="false"
            />
            <Empty v-else-if="activitiesHandle.error.value" class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <template v-else-if="activities.length">
              <StackTable :caption="t('marketing.activitiesTitle')">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.check.cls">
                      <Checkbox
                        :model-value="activityBatch.allSelected.value"
                        :indeterminate="activityBatch.someSelected.value"
                        :aria-label="t('batch.selectAll')"
                        @update:model-value="() => activityBatch.toggleAll()"
                      />
                    </TableHead>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colTitle') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colGift') }}</TableHead>
                    <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('marketing.colTasks') }}</TableHead>
                    <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('marketing.colWindow') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">{{ t('marketing.colLimits') }}</TableHead>
                    <TableHead :class="COL.badge.cls">{{ t('marketing.colPopup') }}</TableHead>
                    <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('marketing.colStatus') }}</TableHead>
                    <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="row in activities" :key="row.id" v-memo="[row, rowBusy]">
                    <TableCell :class="COL.check.cls">
                      <BatchRowCheckbox
                        :ids="activityBatch.selected.value"
                        :id="row.id"
                        :label="row.code"
                        @toggle="activityBatch.toggle(row.id)"
                      />
                    </TableCell>
                    <TableCell :class="COL.name.cls">
                      <div class="flex min-w-0 flex-col">
                        <TruncatedText :text="row.title || row.code" class="text-sm font-medium" />
                        <TruncatedText :text="row.code" class="text-xs text-muted-foreground" />
                      </div>
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <div class="flex w-full min-w-0 flex-col">
                        <TruncatedText :text="giftsTitle(row) || t('marketing.unnamedGift')" />
                        <span class="text-xs text-muted-foreground">{{ giftsValueText(row) }}</span>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.num.cls">{{ row.task_ids.length }}</TableCell>
                    <TableCell :class="COL.datetime.cls">
                      <div class="flex flex-col gap-1">
                        <span class="whitespace-nowrap">{{ windowText(row.starts_at, row.ends_at) }}</span>
                        <Badge variant="outline" class="w-fit text-2xs">{{ t(WINDOW_KEY[windowState(row.starts_at, row.ends_at)]) }}</Badge>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <div class="flex flex-col gap-0.5 text-xs text-muted-foreground tabular-nums">
                        <span>
                          {{ t('marketing.colDailyLimit') }} {{ row.daily_limit ? formatNumber(row.daily_limit) : '∞' }}
                          · {{ t('marketing.colPerUserLimit') }} {{ formatLimit(row.per_user_limit) }}
                        </span>
                        <span>
                          {{ t('marketing.colTotalLimit') }} {{ formatLimit(row.total_limit) }}
                          · {{ t('marketing.colClaimed') }} {{ formatNumber(row.claimed_delivery) }}
                        </span>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.badge.cls">
                      <Badge variant="outline" class="text-2xs">{{ row.popup ? t('marketing.popupOn') : t('marketing.popupOff') }}</Badge>
                    </TableCell>
                    <TableCell :class="COL.state.cls">
                      <StatusSwitchCell
                        :active="row.is_enabled"
                        :disabled="isRowBusy('activities', row.id)"
                        :label="row.title || row.code"
                        :testid="`activity-enabled-${row.id}`"
                        @update:active="(v: boolean) => toggleEnabled('activities', row.id, v, () => activitiesHandle.run())"
                      />
                    </TableCell>
                    <TableCell :class="COL.action.cls">
                      <RowActions :items="[
                        { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEditActivity(row) },
                        { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteActivity(row) },
                      ]"
/>
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
              <PagerBar
                class="mt-4"
                :page="activityPage"
                :page-size="ui.listPageSize"
                :total="activitiesTotal"
                @update:page="(p: number) => { activityPage = p; void activitiesHandle.run() }"
              />
            </template>
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.activitiesEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>

      <!-- Gift codes -->
      <TabsContent value="codes">
        <Card>
          <CardContent class="flex flex-col gap-4">
            <FilterBar>
              <FilterSelect
                width="w-full justify-between font-normal sm:w-48"
                v-model="codeStateFilter"
                :options="codeStateOptions"
                :label="t('marketing.colActive')"
                testid="marketing-codes-state"
              />
              <SearchInput v-model="codeQuery" :placeholder="t('common.search')" testid="marketing-codes-search" />
              <template #actions>
                <Button data-testid="marketing-code-create" @click="openCreateCode">
                  <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                  {{ t('marketing.newCode') }}
                </Button>
              </template>
            </FilterBar>
            <BatchToolbar
              :count="codeBatch.count.value"
              :busy="batchBusy"
              @action="codeBatchAction"
              @clear="codeBatch.clear()"
            />
            <TablePanelSkeleton
              v-if="codeBatchesHandle.phase.value === 'loading'"
              bare
              :gap="4"
              :rows="ui.listPageSize"
              :toolbar="false"
            />
            <Empty v-else-if="codeBatchesHandle.error.value" class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <template v-else-if="codeBatches.length">
              <StackTable :caption="t('marketing.codesTitle')">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.check.cls">
                      <Checkbox
                        :model-value="codeBatch.allSelected.value"
                        :indeterminate="codeBatch.someSelected.value"
                        :aria-label="t('batch.selectAll')"
                        @update:model-value="() => codeBatch.toggleAll()"
                      />
                    </TableHead>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colBatch') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('marketing.colGift') }}</TableHead>
                    <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('marketing.colProgress') }}</TableHead>
                    <TableHead :class="COL.date.cls" data-col-priority="secondary">{{ t('marketing.colExpires') }}</TableHead>
                    <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('marketing.colStatus') }}</TableHead>
                    <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="row in codeBatches" :key="row.id" v-memo="[row, rowBusy]">
                    <TableCell :class="COL.check.cls">
                      <BatchRowCheckbox
                        :ids="codeBatch.selected.value"
                        :id="row.id"
                        :label="row.batch_uid"
                        @toggle="codeBatch.toggle(row.id)"
                      />
                    </TableCell>
                    <TableCell :class="COL.name.cls">
                      <div class="flex w-full min-w-0 flex-col">
                        <TruncatedText :text="row.title || row.batch_uid" class="w-full text-sm font-medium" />
                        <TruncatedText :text="row.batch_uid" class="w-full text-xs text-muted-foreground" />
                      </div>
                    </TableCell>
                    <TableCell :class="COL.text.cls">
                      <div class="flex w-full min-w-0 flex-col">
                        <TruncatedText :text="giftsTitle(row) || t('marketing.unnamedGift')" />
                        <span class="text-xs text-muted-foreground">{{ giftsValueText(row) }}</span>
                      </div>
                    </TableCell>
                    <TableCell :class="COL.num.cls">
                      <span class="tabular-nums">{{ formatNumber(row.redeemed) }} / {{ formatNumber(row.quantity) }}</span>
                    </TableCell>
                    <TableCell :class="COL.date.cls">{{ row.expires_at ? formatDateOnly(row.expires_at) : t('marketing.noExpiry') }}</TableCell>
                    <TableCell :class="COL.state.cls">
                      <StatusSwitchCell
                        :active="row.is_active"
                        :disabled="isRowBusy('codes', row.id)"
                        :label="row.title || row.batch_uid"
                        :testid="`code-enabled-${row.id}`"
                        @update:active="(v: boolean) => toggleEnabled('codes', row.id, v, () => codeBatchesHandle.run())"
                      />
                    </TableCell>
                    <TableCell :class="COL.action.cls">
                      <RowActions :items="[
                        { key: 'items', label: t('marketing.viewCodes'), icon: ListTree, onSelect: () => openCodeItems(row) },
                        { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => deleteCodeBatch(row) },
                      ]"
/>
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
              <PagerBar
                class="mt-4"
                :page="codePage"
                :page-size="ui.listPageSize"
                :total="codeBatchesTotal"
                @update:page="(p: number) => { codePage = p; void codeBatchesHandle.run() }"
              />
            </template>
            <Empty v-else class="py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon"><MorphIcon :icon="Plus" reducedMotion="user" /></EmptyMedia>
                <EmptyTitle>{{ t('marketing.codesEmpty') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          </CardContent>
        </Card>
      </TabsContent>
    </Tabs>

    <!-- Gift dialog -->
    <Dialog v-model:open="giftOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ giftEditing ? t('marketing.editGift') : t('marketing.newGift') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4 @min-stack:grid-cols-2">
          <div class="flex flex-col gap-2">
            <FieldLabel for="gift-kind">{{ t('marketing.colKind') }}</FieldLabel>
            <Select v-model="giftForm.kind">
              <SelectTrigger id="gift-kind" :aria-label="t('marketing.colKind')">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="balance">{{ t('marketing.kindBalance') }}</SelectItem>
                <SelectItem value="tokens">{{ t('marketing.kindTokens') }}</SelectItem>
                <SelectItem value="subscription" disabled>{{ t('marketing.kindSubscriptionSoon') }}</SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="gift-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="gift-title" v-model="giftForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="gift-desc">{{ t('marketing.colDescription') }}</FieldLabel>
            <Textarea id="gift-desc" v-model="giftForm.description" rows="2" :placeholder="t('marketing.descriptionPlaceholder')" />
          </div>
          <div v-if="giftForm.kind === 'balance'" class="flex flex-col gap-2">
            <FieldLabel for="gift-amount">{{ t('marketing.colAmountUsd') }}</FieldLabel>
            <NumberInput id="gift-amount" v-model="giftForm.amountUsd" :min="0.01" :step="0.01" />
          </div>
          <template v-else-if="giftForm.kind === 'tokens'">
            <div class="flex flex-col gap-2">
              <FieldLabel for="gift-tokens">{{ t('marketing.colTokens') }}</FieldLabel>
              <NumberInput id="gift-tokens" v-model="giftForm.tokens" :min="1" />
            </div>
            <div class="flex flex-col gap-2 @min-stack:col-span-2">
              <FieldLabel for="gift-models">{{ t('marketing.colModels') }}</FieldLabel>
              <MultiSelectCombobox
                id="gift-models"
                v-model="giftForm.modelIds"
                :options="modelValueOptions.map(o => o.value)"
                :option-labels="modelLabels"
                :show-icons="false"
                :label="t('marketing.colModels')"
                :placeholder="t('marketing.selectModels')"
              />
            </div>
          </template>
          <div class="flex flex-col gap-2">
            <FieldLabel for="gift-days">{{ t('marketing.colDays') }}</FieldLabel>
            <NumberInput id="gift-days" v-model="giftForm.validDays" :min="0" />
          </div>
          <div class="flex items-center justify-between @min-stack:col-span-2">
            <FieldLabel for="gift-enabled">{{ t('marketing.colEnabled') }}</FieldLabel>
            <Switch id="gift-enabled" v-model="giftForm.isEnabled" :aria-label="t('marketing.colEnabled')" />
          </div>
        </div>
        <p v-if="giftError" class="text-sm text-destructive" role="alert" data-testid="gift-save-error">
          {{ giftError.param ? `${giftError.param}: ` : '' }}{{ giftError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="giftOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="giftSaving" @click="saveGift">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- Task dialog -->
    <Dialog v-model:open="taskOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ taskEditing ? t('marketing.editTask') : t('marketing.newTask') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4">
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="task-title" v-model="taskForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-desc">{{ t('marketing.colDescription') }}</FieldLabel>
            <Textarea id="task-desc" v-model="taskForm.description" rows="2" :placeholder="t('marketing.descriptionPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="task-condition">{{ t('marketing.colCondition') }}</FieldLabel>
            <div id="task-condition">
              <MarketingConditionEditor
                v-model="taskForm.condition"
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

    <!-- Activity dialog -->
    <Dialog v-model:open="activityOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ activityEditing ? t('marketing.editActivity') : t('marketing.newActivity') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4 @min-stack:grid-cols-2">
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="activity-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="activity-title" v-model="activityForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="activity-desc">{{ t('marketing.colDescription') }}</FieldLabel>
            <Textarea id="activity-desc" v-model="activityForm.description" rows="2" :placeholder="t('marketing.descriptionPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-gift">{{ t('marketing.colGift') }}</FieldLabel>
            <MultiSelectCombobox
              id="activity-gift"
              v-model="activityForm.giftIds"
              :options="giftSelectOptions.map(o => o.value)"
              :option-labels="giftLabels"
              :show-icons="false"
              :label="t('marketing.colGift')"
              :placeholder="t('marketing.selectGift')"
            />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-tasks">{{ t('marketing.colTasks') }}</FieldLabel>
            <MultiSelectCombobox
              id="activity-tasks"
              v-model="activityForm.taskIds"
              :options="taskSelectOptions.map(o => o.value)"
              :option-labels="taskLabels"
              :show-icons="false"
              :label="t('marketing.colTasks')"
              :placeholder="t('marketing.selectTasks')"
            />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-start">{{ t('marketing.startsAt') }}</FieldLabel>
            <DatePicker id="activity-start" v-model="activityForm.startsAt" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-end">{{ t('marketing.endsAt') }}</FieldLabel>
            <DatePicker id="activity-end" v-model="activityForm.endsAt" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-daily">{{ t('marketing.colDailyLimit') }}</FieldLabel>
            <NumberInput id="activity-daily" v-model="activityForm.dailyLimit" :min="0" :placeholder="t('marketing.dailyLimitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-total">{{ t('marketing.colTotalLimit') }}</FieldLabel>
            <NumberInput id="activity-total" v-model="activityForm.totalLimit" :min="1" :placeholder="t('marketing.limitPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="activity-per-user">{{ t('marketing.colPerUserLimit') }}</FieldLabel>
            <NumberInput id="activity-per-user" v-model="activityForm.perUserLimit" :min="1" :placeholder="t('marketing.limitPlaceholder')" />
          </div>
          <div class="flex items-center justify-between">
            <FieldLabel for="activity-popup">{{ t('marketing.colPopup') }}</FieldLabel>
            <Switch id="activity-popup" v-model="activityForm.popup" :aria-label="t('marketing.colPopup')" />
          </div>
          <div class="flex items-center justify-between">
            <FieldLabel for="activity-enabled">{{ t('marketing.colEnabled') }}</FieldLabel>
            <Switch id="activity-enabled" v-model="activityForm.isEnabled" :aria-label="t('marketing.colEnabled')" />
          </div>
        </div>
        <p v-if="activityError" class="text-sm text-destructive" role="alert" data-testid="activity-save-error">
          {{ activityError.param ? `${activityError.param}: ` : '' }}{{ activityError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="activityOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="activitySaving" @click="saveActivity">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- Gift-code batch create dialog -->
    <Dialog v-model:open="codeOpen">
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{{ t('marketing.newCode') }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4">
          <div class="flex flex-col gap-2">
            <FieldLabel for="code-gift">{{ t('marketing.colGift') }}</FieldLabel>
            <MultiSelectCombobox
              id="code-gift"
              v-model="codeForm.giftIds"
              :options="giftSelectOptions.map(o => o.value)"
              :option-labels="giftLabels"
              :show-icons="false"
              :label="t('marketing.colGift')"
              :placeholder="t('marketing.selectGift')"
            />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="code-title">{{ t('marketing.colTitle') }}</FieldLabel>
            <Input id="code-title" v-model="codeForm.title" :placeholder="t('marketing.titlePlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="code-memo">{{ t('marketing.colMemo') }}</FieldLabel>
            <Input id="code-memo" v-model="codeForm.memo" :placeholder="t('marketing.memoPlaceholder')" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="code-quantity">{{ t('marketing.colQuantity') }}</FieldLabel>
            <NumberInput id="code-quantity" v-model="codeForm.quantity" :min="1" />
          </div>
          <div class="flex flex-col gap-2">
            <FieldLabel for="code-expires">{{ t('marketing.colExpires') }}</FieldLabel>
            <DatePicker id="code-expires" v-model="codeForm.expiresAt" />
          </div>
        </div>
        <p v-if="codeError" class="text-sm text-destructive" role="alert" data-testid="code-save-error">
          {{ codeError.param ? `${codeError.param}: ` : '' }}{{ codeError.message }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="codeOpen = false">{{ t('common.cancel') }}</Button>
          <Button :disabled="codeSaving" @click="saveCodeBatch">{{ t('common.save') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- Batch code items -->
    <Dialog v-model:open="codeItemsOpen">
      <DialogContent :class="DIALOG_WIDTH['3xl']">
        <DialogHeader>
          <DialogTitle>{{ t('marketing.codeItemsTitle') }} · {{ codeItemsBatch?.title || codeItemsBatch?.batch_uid }}</DialogTitle>
        </DialogHeader>
        <TablePanelSkeleton v-if="codeItemsLoading" bare :gap="0" :rows="ui.listPageSize" :toolbar="false" />
        <template v-else-if="codeItems.length">
          <StackTable :caption="t('marketing.codeItemsTitle')">
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colCode') }}</TableHead>
                <TableHead :class="COL.num.cls">{{ t('marketing.colRedeemed') }}</TableHead>
                <TableHead :class="COL.date.cls">{{ t('marketing.colExpires') }}</TableHead>
                <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('marketing.colStatus') }}</TableHead>
                <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow v-for="item in codeItems" :key="item.id">
                <TableCell :class="COL.name.cls"><span class="font-mono text-xs">{{ item.code_hint }}</span></TableCell>
                <TableCell :class="COL.num.cls">{{ formatNumber(item.redeemed) }} / {{ formatNumber(item.max_uses) }}</TableCell>
                <TableCell :class="COL.date.cls">{{ item.expires_at ? formatDateOnly(item.expires_at) : t('marketing.noExpiry') }}</TableCell>
                <TableCell :class="COL.state.cls">
                  <Badge :variant="item.is_active ? 'default' : 'secondary'">{{ item.is_active ? t('marketing.enabled') : t('marketing.disabled') }}</Badge>
                </TableCell>
                <TableCell :class="COL.action.cls">
                  <div class="flex items-center justify-end gap-1">
                    <Button variant="ghost" size="sm" :data-testid="`code-item-reveal-${item.id}`" @click="revealCode(item)">
                      {{ t('marketing.revealCode') }}
                    </Button>
                    <Button variant="ghost" size="sm" :data-testid="`code-item-claims-${item.id}`" @click="openClaims(item)">
                      {{ t('marketing.claimsAction') }}
                    </Button>
                  </div>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <PagerBar
            class="mt-4"
            :page="codeItemsPage"
            :page-size="20"
            :total="codeItemsTotal"
            :persist-page-size="false"
            @update:page="(p: number) => { codeItemsPage = p; void loadCodeItems() }"
          />
        </template>
        <Empty v-else class="py-8">
          <EmptyHeader><EmptyTitle>{{ t('marketing.codeItemsEmpty') }}</EmptyTitle></EmptyHeader>
        </Empty>
      </DialogContent>
    </Dialog>

    <!-- Code redemption records -->
    <Dialog v-model:open="claimsOpen">
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>{{ t('marketing.claimsTitle') }} · {{ claimsItem?.code_hint }}</DialogTitle>
        </DialogHeader>
        <TablePanelSkeleton v-if="claimsLoading" bare :gap="0" :rows="ui.listPageSize" :toolbar="false" />
        <template v-else-if="claims.length">
          <StackTable :caption="t('marketing.claimsTitle')">
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('marketing.colUser') }}</TableHead>
                <TableHead :class="COL.datetime.cls">{{ t('marketing.colClaimedAt') }}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow v-for="row in claims" :key="row.id">
                <TableCell :class="COL.name.cls"><TruncatedText :text="row.username || EMPTY_VALUE" /></TableCell>
                <TableCell :class="COL.datetime.cls">{{ formatDateTime(row.redeemed_at) }}</TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <PagerBar
            class="mt-4"
            :page="claimsPage"
            :page-size="ui.listPageSize"
            :total="claimsTotal"
            :persist-page-size="false"
            @update:page="(p: number) => { claimsPage = p; void loadClaims() }"
          />
        </template>
        <Empty v-else class="py-8">
          <EmptyHeader><EmptyTitle>{{ t('marketing.claimsEmpty') }}</EmptyTitle></EmptyHeader>
        </Empty>
      </DialogContent>
    </Dialog>

    <KeyPlaintextDialog
      v-model:open="plainOpen"
      :title="plainTitle"
      :value="plainValue"
      :loading="plainValue === null"
    />
  </div>
</template>
