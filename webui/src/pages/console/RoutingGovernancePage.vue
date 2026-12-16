<script setup lang="ts">
/**
 * 路由治理(SAMARIUM_V1 D4,第六十次业主要求④「路由策略支持在前端界面统一
 * 管理配置,而不是黑箱」)。三分区(Tab 身份在路径段,V115):
 * * 策略注册表:RoutePolicy CRUD + 启停(PRASEODYMIUM 注册表面,PRASEODYMIUM_V1 D1);
 * * 归因规则:ErrorRule CRUD + 优先级拖拽重排(ADR-P3);
 * * 健康与回放:腿熔断快照 + 账号窗人工解除(AC-RG4)+ 决策链回放(ADR-P6)。
 *
 * 数据面 = 既有 `routingApi` 全量(D4 前零页面消费的黑箱面);策略创建/编辑
 * 走弹窗表单(kind 闭集下拉 + params JSON 文本域,写路径校验归后端)。
 */
import { computed, ref, watch } from 'vue'
import { Inbox, SquarePen, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { routingApi } from '@/api'
import type { ErrorRuleDto, LegHealthRowDto, RoutingDecisionDto, RoutingPolicyDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t, type MessageKey } from '@/locales'
import { notifyError, notifyFromApiError, notifySuccess } from '@/lib/notify'
import { useConfirm } from '@/composables/useConfirm'
import { EMPTY_VALUE, formatEpochSeconds } from '@/lib/format'
import { formatNumber } from '@/lib/money'
import { COL } from '@/lib/columns'
import { LoadingOverlay } from '@/lib/components'
import { NumberInput } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { SettingsSwitchRow } from '@/lib/components'
import { PagerBar, RowActions, StackTable, TablePanelSkeleton } from '@/lib/components'
import { useClientPager } from '@/composables/useClientPager'
import { TruncatedText } from '@/lib/components'
import { LatencyCell } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { FieldDescription, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { ErrorRegistryCard, ProtocolsCard } from '@/lib/components'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Textarea } from '@/components/ui/textarea'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { useTabView } from '@/composables/useTabView'

const { ask } = useConfirm()

const TABS = ['policies', 'rules', 'health'] as const
const { tab } = useTabView(TABS, 'policies')
// ─── 策略注册表 ──────────────────────────────────────────────────────────────
const policiesHandle = useAsyncData((signal) => routingApi.policies(signal))
const policies = computed<RoutingPolicyDto[]>(() => policiesHandle.data.value ?? [])

// UNTRIHEXIUM_V1 令⑧:行级 upsert(命中 patch / 未命中头插),零整表重取
function upsertPolicy(row: RoutingPolicyDto): void {
  const hit = policiesHandle.patchItem<RoutingPolicyDto>(r => r.id === row.id, () => row)
  if (!hit) {
    const cur = policiesHandle.data.value
    if (cur) policiesHandle.data.value = [row, ...cur]
  }
}
// WO-123 令⑨:五表客户端分页同律(管理面低频 + 已有全量拉取)
const { page: policyPage, pageSize: policyPageSize, paged: policiesPaged, total: policiesTotal } = useClientPager(() => policies.value)

/** 内置策略 kind 闭集(与 Rust `RoutePolicyKind::as_str` 词表同源) */
const POLICY_KINDS = [
  { value: 'priority_weight', labelKey: 'routing.kindPriorityWeight' },
  { value: 'weighted_round_robin', labelKey: 'routing.kindWeightedRoundRobin' },
  { value: 'failover', labelKey: 'routing.kindFailover' },
  { value: 'random', labelKey: 'routing.kindRandom' },
  { value: 'least_inflight', labelKey: 'routing.kindLeastInflight' },
  { value: 'least_cost', labelKey: 'routing.kindLeastCost' },
] as const
function kindLabel(kind: string): string {
  return t((POLICY_KINDS.find(k => k.value === kind)?.labelKey ?? 'routing.kindUnknown') as MessageKey)
}

const policyDialogOpen = ref(false)
const policyEditing = ref<RoutingPolicyDto | null>(null)
const policyForm = ref({ name: '', kind: 'priority_weight', params: '{}', is_active: true })
const policyBusy = ref(false)

function openPolicyCreate(): void {
  policyEditing.value = null
  policyForm.value = { name: '', kind: 'priority_weight', params: '{}', is_active: true }
  policyDialogOpen.value = true
}
function openPolicyEdit(p: RoutingPolicyDto): void {
  policyEditing.value = p
  policyForm.value = {
    name: p.name,
    kind: p.kind,
    params: p.params ? JSON.stringify(p.params, null, 2) : '{}',
    is_active: p.is_active,
  }
  policyDialogOpen.value = true
}

async function savePolicy(): Promise<void> {
  if (policyBusy.value) return
  let params: Record<string, unknown> = {}
  const raw = policyForm.value.params.trim()
  if (raw !== '') {
    try {
      params = JSON.parse(raw) as Record<string, unknown>
    }
    catch {
      notifyError(new Error(t('routing.paramsInvalidJson')))
      return
    }
  }
  policyBusy.value = true
  try {
    // UNTRIHEXIUM_V1 令⑧(2026-11-19):创建/编辑回传单行快照 ⇒ 行级原位更新
    // (编辑 patch、创建头插),零整列表 refetch
    if (policyEditing.value) {
      const saved = await routingApi.updatePolicy(policyEditing.value.id, { ...policyForm.value, params })
      upsertPolicy(saved)
      notifySuccess('routing.policySaved')
    }
    else {
      upsertPolicy(await routingApi.createPolicy({ ...policyForm.value, params }))
      notifySuccess('routing.policyCreated')
    }
    policyDialogOpen.value = false
  }
  catch (e) {
    notifyFromApiError(e)
  }
  finally {
    policyBusy.value = false
  }
}

async function deletePolicy(p: RoutingPolicyDto): Promise<void> {
  const ok = await ask({
    title: t('routing.policyDeleteTitle', { name: p.name }),
    body: t('routing.policyDeleteBody'),
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await routingApi.deletePolicy(p.id)
    notifySuccess('routing.policyDeleted')
    policiesHandle.removeItem<RoutingPolicyDto>(r => r.id === p.id)
  }
  catch (e) {
    notifyFromApiError(e)
  }
}

async function togglePolicy(p: RoutingPolicyDto, on: boolean): Promise<void> {
  try {
    const saved = await routingApi.updatePolicy(p.id, { name: p.name, kind: p.kind, params: p.params ?? {}, is_active: on })
    upsertPolicy(saved)
  }
  catch (e) {
    notifyFromApiError(e)
  }
}

// THULIUM_V1 D8(令⑤):归因规则行内启停(旧形态无行内开关,只有弹窗「启用」项 +
// 表格「开/关」Badge;Badge 删后补裸 Switch 的写路径,与 togglePolicy 同律)。
async function toggleRule(r: ErrorRuleDto, on: boolean): Promise<void> {
  try {
    // 全字段回写(PUT 语义;DTO 直通 = 零表单映射漂移),仅 is_active 为本开关意图
    await routingApi.updateErrorRule(r.id, {
      name: r.name,
      priority: r.priority,
      match_status: r.match_status,
      match_code: r.match_code,
      match_keyword: r.match_keyword,
      failure_class: r.failure_class,
      is_active: on,
    })
    void rulesHandle.run()
  }
  catch (e) {
    notifyFromApiError(e)
  }
}

// ─── 归因规则 ────────────────────────────────────────────────────────────────
const rulesHandle = useAsyncData((signal) => routingApi.errorRules(signal))
const rules = computed<ErrorRuleDto[]>(() => rulesHandle.data.value ?? [])
const { page: rulePage, pageSize: rulePageSize, paged: rulesPaged, total: rulesTotal } = useClientPager(() => rules.value)
// UNBITRIUM_V1 D4:词面与后端闭集等值(= drivers-trait FailureClass::as_str;
// admin.rs 规则校验同源)。旧形 'transient/…' 六词不在后端词表内 ⇒ UI 创建的
// 规则恒不生效(apply_rule_class 不识别)—— 不合规缺陷随本批收口。
const FAILURE_CLASSES = [
  'credential', 'quota', 'capacity', 'model_unavailable', 'unsupported_param',
  'invalid_payload', 'upstream_server_error', 'transport', 'parse',
  'build_request', 'unsupported', 'envelope_unrecognized', 'billing',
  'upstream_rejected',
] as const

const ruleDialogOpen = ref(false)
const ruleEditing = ref<ErrorRuleDto | null>(null)
const ruleForm = ref({
  name: '',
  priority: 100,
  match_status: '',
  match_code: '',
  match_keyword: '',
  failure_class: 'parse',
  is_active: true,
  // HYDRARGYUM_V1 D6d(令③ / 审计 V-009/V-015):三输出列(空 = 沿用现行为)
  stable_code: '',
  message_override: '',
  client_visible: true,
})
const ruleBusy = ref(false)

function openRuleCreate(): void {
  ruleEditing.value = null
  ruleForm.value = { name: '', priority: 100, match_status: '', match_code: '', match_keyword: '', failure_class: 'parse', is_active: true, stable_code: '', message_override: '', client_visible: true }
  ruleDialogOpen.value = true
}
function openRuleEdit(r: ErrorRuleDto): void {
  ruleEditing.value = r
  ruleForm.value = {
    name: r.name ?? '',
    priority: r.priority,
    match_status: r.match_status === null ? '' : String(r.match_status),
    match_code: r.match_code ?? '',
    match_keyword: r.match_keyword ?? '',
    failure_class: r.failure_class,
    is_active: r.is_active,
    stable_code: r.stable_code ?? '',
    message_override: r.message_override ?? '',
    client_visible: r.client_visible ?? true,
  }
  ruleDialogOpen.value = true
}

async function saveRule(): Promise<void> {
  if (ruleBusy.value) return
  const statusRaw = ruleForm.value.match_status.trim()
  const body = {
    name: ruleForm.value.name === '' ? undefined : ruleForm.value.name,
    priority: ruleForm.value.priority,
    match_status: statusRaw === '' ? null : Number(statusRaw),
    match_code: ruleForm.value.match_code === '' ? null : ruleForm.value.match_code,
    match_keyword: ruleForm.value.match_keyword === '' ? null : ruleForm.value.match_keyword,
    failure_class: ruleForm.value.failure_class,
    is_active: ruleForm.value.is_active,
    // 空串 = 清除(服务端三态:缺省不改 / null 清除 / 值覆写)
    stable_code: ruleForm.value.stable_code === '' ? null : ruleForm.value.stable_code,
    message_override: ruleForm.value.message_override === '' ? null : ruleForm.value.message_override,
    client_visible: ruleForm.value.client_visible,
  }
  ruleBusy.value = true
  try {
    if (ruleEditing.value) {
      await routingApi.updateErrorRule(ruleEditing.value.id, body)
      notifySuccess('routing.ruleSaved')
    }
    else {
      await routingApi.createErrorRule(body)
      notifySuccess('routing.ruleCreated')
    }
    ruleDialogOpen.value = false
    void rulesHandle.run()
  }
  catch (e) {
    notifyFromApiError(e)
  }
  finally {
    ruleBusy.value = false
  }
}

async function deleteRule(r: ErrorRuleDto): Promise<void> {
  const ok = await ask({
    title: t('routing.ruleDeleteTitle', { name: r.name ?? String(r.id) }),
    body: t('routing.ruleDeleteBody'),
    confirmText: t('common.delete'),
  })
  if (!ok) return
  try {
    await routingApi.deleteErrorRule(r.id)
    notifySuccess('routing.ruleDeleted')
    void rulesHandle.run()
  }
  catch (e) {
    notifyFromApiError(e)
  }
}

/** 拖拽重排(数组序 = priority 升序目标态;ADR-P3 reorder API) */
const dragIndex = ref<number | null>(null)
async function onRuleDrop(target: number): Promise<void> {
  const from = dragIndex.value
  dragIndex.value = null
  if (from === null || from === target) return
  const ordered = [...rules.value]
  const [moved] = ordered.splice(from, 1)
  if (!moved) return
  ordered.splice(target, 0, moved)
  try {
    await routingApi.reorderErrorRules(ordered.map(r => r.id))
    notifySuccess('routing.rulesReordered')
    void rulesHandle.run()
  }
  catch (e) {
    notifyFromApiError(e)
  }
}

// ─── 健康与回放 ──────────────────────────────────────────────────────────────
const healthHandle = useAsyncData((signal) => routingApi.legHealth(signal))
const legs = computed<LegHealthRowDto[]>(() => healthHandle.data.value ?? [])
const { page: legPage, pageSize: legPageSize, paged: legsPaged, total: legsTotal } = useClientPager(() => legs.value)

function legStateBadge(state: LegHealthRowDto['state']): { variant: 'default' | 'secondary' | 'destructive', label: string } {
  if (state === 'open') return { variant: 'destructive', label: t('routing.legOpen') }
  if (state === 'half_open') return { variant: 'secondary', label: t('routing.legHalfOpen') }
  return { variant: 'secondary', label: t('routing.legClosed') }
}

/** 账号窗人工解除(AC-RG4;输入 channel_id + account_key) */
const resetChannelId = ref('')
const resetAccountKey = ref('')
const resetBusy = ref(false)
const validChannelId = computed(() => {
  const cid = Number(resetChannelId.value)
  return Number.isInteger(cid) && cid > 0
})
async function resetAccountWindow(): Promise<void> {
  const cid = Number(resetChannelId.value)
  if (!validChannelId.value || resetAccountKey.value.trim() === '' || resetBusy.value) return
  resetBusy.value = true
  try {
    const ok = await routingApi.resetAccountWindow(cid, resetAccountKey.value.trim())
    notifySuccess(ok ? 'routing.accountWindowReset' : 'routing.accountWindowNone')
    resetAccountKey.value = ''
  }
  catch (e) {
    notifyFromApiError(e)
  }
  finally {
    resetBusy.value = false
  }
}

// ─── HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):账号禁用窗列表 ──────────
// 事实源 = `upstream_account_blocks`(DB,跨重启);`cooling` = 本实例 TTL 窗
// (进程内瞬态,重启即清 —— 两视图分开如实呈现,禁混成一个「窗列表」)。
// BERKELIUM D8(令⑦):arrayKey 声明载荷数组 ⇒ 骨架/错误/空三态互斥(旧形态首载闪空态)。
const blocksHandle = useAsyncData((signal) => routingApi.accountBlocks(signal), { arrayKey: 'blocks' })
const blocks = computed(() => blocksHandle.data.value?.blocks ?? [])
const { page: blockPage, pageSize: blockPageSize, paged: blocksPaged, total: blocksTotal } = useClientPager(() => blocks.value)
const coolingWindows = computed(() => blocksHandle.data.value?.cooling ?? [])
const resolveBusy = ref('')
async function resolveBlock(channelId: number, accountKey: string): Promise<void> {
  const id = `${channelId}/${accountKey}`
  if (resolveBusy.value) return
  resolveBusy.value = id
  try {
    const ok = await routingApi.resetAccountWindow(channelId, accountKey)
    notifySuccess(ok ? 'routing.accountWindowReset' : 'routing.accountWindowNone')
    await blocksHandle.run()
  }
  catch (e) {
    notifyFromApiError(e)
  }
  finally {
    resolveBusy.value = ''
  }
}

/** 决策链回放(AC-RG6;request_id 精确查询) */
const replayRequestId = ref('')
const replayBusy = ref(false)
const replayRows = ref<RoutingDecisionDto[] | null>(null)
// 回放结果集(精确查询,天然有界)同律接分页器
const { page: replayPage, pageSize: replayPageSize, paged: replayRowsPaged, total: replayTotal } = useClientPager(() => replayRows.value ?? [])
async function runReplay(): Promise<void> {
  const rid = replayRequestId.value.trim()
  if (rid === '' || replayBusy.value) return
  replayBusy.value = true
  replayRows.value = null
  try {
    replayRows.value = await routingApi.replay(rid)
  }
  catch (e) {
    notifyFromApiError(e)
  }
  finally {
    replayBusy.value = false
  }
}

const errOf = (h: { error: { value: unknown } }): boolean => h.error.value !== null && h.error.value !== undefined
watch([policiesHandle.error, rulesHandle.error, healthHandle.error, blocksHandle.error], (errs) => {
  const first = errs.find(e => e)
  if (first) notifyError(first)
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('nav.routingGovernance')" />

    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger class="h-9!"
          v-for="tb in TABS"
          :key="tb"
          :value="tb"
        >
          {{ t(({
            policies: 'routing.tabPolicies',
            rules: 'routing.tabRules',
            health: 'routing.tabHealth',
          } as const)[tb]) }}
        </TabsTrigger>
      </TabsList>
    </Tabs>

    <!-- SAMARIUM_V1 D5/D6:协议注册表卡(路由的准入面,与策略注册表同域) -->
    <ProtocolsCard />

    <!-- ─── 策略注册表 ─── -->
    <Card v-if="tab === 'policies'">
      <CardHeader>
        <CardTitle>
          {{ t('routing.policiesTitle') }}
        </CardTitle>
      </CardHeader>
      <CardContent class="relative">
        <div class="mb-3 flex justify-end">
          <Button
            size="sm"
            data-testid="routing-policy-create"
            @click="openPolicyCreate"
          >
            {{ t('routing.policyCreate') }}
          </Button>
        </div>
        <TablePanelSkeleton
          v-if="policiesHandle.phase.value === 'loading'"
          bare
          :gap="0"
          :rows="policyPageSize"
          :toolbar="false"
        />
        <Empty
          v-else-if="errOf(policiesHandle)"
          class="py-8"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <Empty
          v-else-if="policies.length === 0"
          class="py-8"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('routing.policiesEmpty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <StackTable
          v-else
          :caption="t('routing.tabPolicies')"
        >
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('routing.colName') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('routing.colKind') }}</TableHead>
              <TableHead :class="COL.datetime.cls" data-col-display="metric">{{ t('metrics.time') }}</TableHead>
              <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('routing.colActive') }}</TableHead>
              <TableHead :class="COL.action.cls" data-col-display="action" />
            </TableRow>
          </TableHeader><TableBody>
            <TableRow
              v-for="p in policiesPaged"
              :key="p.id"
              data-testid="routing-policy-row"
            >
              <TableCell :class="COL.name.cls">
                <TruncatedText :text="p.name" />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <Badge variant="outline">{{ kindLabel(p.kind) }}</Badge>
              </TableCell>
              <TableCell :class="COL.datetime.cls">
                {{ formatEpochSeconds(p.created_at) }}
              </TableCell>
              <TableCell :class="COL.state.cls">
                <span class="flex justify-end">
                  <Switch
                    :model-value="p.is_active"
                    :aria-label="t('routing.colActive')"
                    :data-testid="`routing-policy-active-${p.id}`"
                    @update:model-value="(v) => void togglePolicy(p, v === true)"
                  />
                </span>
              </TableCell>
              <TableCell :class="COL.action.cls">
                <RowActions
                  :items="[
                    { key: 'edit', label: t('common.edit'), icon: SquarePen, onSelect: () => openPolicyEdit(p) },
                    { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => void deletePolicy(p) },
                  ]"
                />
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar class="mt-4" :page="policyPage" :page-size="policyPageSize" :total="policiesTotal" @update:page="(p: number) => (policyPage = p)"  @update:page-size="(s: number) => (policyPageSize = s)"/>
        <LoadingOverlay :active="policiesHandle.loadedOnce.value && policiesHandle.loading.value" />
      </CardContent>
    </Card>

    <!-- ─── 归因规则(含错误契约登记簿)─── -->
    <template v-else-if="tab === 'rules'">
    <Card>
      <CardHeader>
        <CardTitle>
          {{ t('routing.tabRules') }}
        </CardTitle>
      </CardHeader>
      <CardContent class="relative">
        <div class="mb-3 flex justify-end">
          <Button
            size="sm"
            data-testid="routing-rule-create"
            @click="openRuleCreate"
          >
            {{ t('routing.ruleCreate') }}
          </Button>
        </div>
        <TablePanelSkeleton
          v-if="rulesHandle.phase.value === 'loading'"
          bare
          :gap="0"
          :rows="rulePageSize"
          :toolbar="false"
        />
        <Empty
          v-else-if="errOf(rulesHandle)"
          class="py-8"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <Empty
          v-else-if="rules.length === 0"
          class="py-8"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('routing.rulesEmpty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <StackTable
          v-else
          :caption="t('routing.tabRules')"
        >
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.num.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colPriority') }}</TableHead>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('routing.colName') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('routing.colMatch') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colFailureClass') }}</TableHead>
              <TableHead :class="COL.num.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colHits') }}</TableHead>
              <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('routing.colActive') }}</TableHead>
              <TableHead :class="COL.action.cls" data-col-display="action" />
            </TableRow>
          </TableHeader><TableBody>
            <TableRow
              v-for="(r, i) in rulesPaged"
              :key="r.id"
              draggable="true"
              data-testid="routing-rule-row"
              @dragstart="dragIndex = i"
              @dragover.prevent
              @drop="onRuleDrop(i)"
            >
              <TableCell :class="COL.num.cls">
                {{ r.priority }}
              </TableCell>
              <TableCell :class="COL.name.cls">
                <TruncatedText :text="r.name ?? EMPTY_VALUE" />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <TruncatedText
                  class="font-mono text-xs"
                  :text="[r.match_status !== null ? `status=${r.match_status}` : null,
                          r.match_code, r.match_keyword].filter(Boolean).join(' & ') || EMPTY_VALUE"
                />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <Badge variant="outline">{{ r.failure_class }}</Badge>
              </TableCell>
              <TableCell :class="COL.num.cls">
                {{ formatNumber(r.hit_count) }}
              </TableCell>
              <!-- THULIUM_V1 D8(令⑤):删「开/关」Badge 双载体,换裸 Switch ——
                   与同页策略表(`routing-policy-active-*`)同轨;testid 便于断言 -->
              <TableCell :class="COL.state.cls">
                <span class="flex justify-end">
                  <Switch
                    :model-value="r.is_active"
                    :aria-label="t('routing.colActive')"
                    :data-testid="`routing-rule-active-${r.id}`"
                    @update:model-value="(v) => void toggleRule(r, v === true)"
                  />
                </span>
              </TableCell>
              <TableCell :class="COL.action.cls">
                <RowActions
                  :items="[
                    { key: 'edit', label: t('common.edit'), icon: SquarePen, onSelect: () => openRuleEdit(r) },
                    { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => void deleteRule(r) },
                  ]"
                />
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar class="mt-4" :page="rulePage" :page-size="rulePageSize" :total="rulesTotal" @update:page="(p: number) => (rulePage = p)"  @update:page-size="(s: number) => (rulePageSize = s)"/>
        <LoadingOverlay :active="rulesHandle.loadedOnce.value && rulesHandle.loading.value" />
      </CardContent>
    </Card>

      <!-- HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):错误契约登记簿 -->
      <ErrorRegistryCard />
    </template>

    <!-- ─── 健康与回放 ─── -->
    <template v-else>
      <Card>
        <CardHeader>
          <CardTitle>
            {{ t('routing.legHealthTitle') }}
          </CardTitle>
        </CardHeader>
        <CardContent class="relative">
          <TablePanelSkeleton
            v-if="healthHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="legPageSize"
            :toolbar="false"
          />
          <Empty
            v-else-if="errOf(healthHandle)"
            class="py-8"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty
            v-else-if="legs.length === 0"
            class="py-8"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="Inbox" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('routing.legsAllHealthy') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <StackTable
            v-else
            :caption="t('routing.legHealthTitle')"
          >
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.num.cls" data-col-display="identity">{{ t('routing.colChannel') }}</TableHead>
                <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('routing.colCredential') }}</TableHead>
                <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('routing.colLegState') }}</TableHead>
                <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('routing.colStreak') }}</TableHead>
                <TableHead :class="COL.datetime.cls" data-col-display="metric">{{ t('routing.colUntil') }}</TableHead>
              </TableRow>
            </TableHeader><TableBody>
              <TableRow
                v-for="(l, i) in legsPaged"
                :key="`${l.channel_id}-${l.endpoint_id}-${l.credential_id}-${i}`"
                data-testid="routing-leg-row"
              >
                <TableCell :class="COL.num.cls">
                  {{ l.channel_id }}
                </TableCell>
                <TableCell :class="COL.num.cls">
                  {{ l.credential_id ?? EMPTY_VALUE }}
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <Badge :variant="legStateBadge(l.state).variant">{{ legStateBadge(l.state).label }}</Badge>
                </TableCell>
                <TableCell :class="COL.num.cls">
                  {{ l.streak }}
                </TableCell>
                <TableCell :class="COL.datetime.cls">
                  {{ l.until_epoch > 0 ? formatEpochSeconds(l.until_epoch) : EMPTY_VALUE }}
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <PagerBar class="mt-4" :page="legPage" :page-size="legPageSize" :total="legsTotal" @update:page="(p: number) => (legPage = p)"  @update:page-size="(s: number) => (legPageSize = s)"/>
          <LoadingOverlay :active="healthHandle.loadedOnce.value && healthHandle.loading.value" />
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>
            {{ t('routing.accountWindowTitle') }}
          </CardTitle>
        </CardHeader>
        <CardContent>
          <form
            class="flex flex-wrap items-center gap-2"
            novalidate
            @submit.prevent="() => void resetAccountWindow()"
          >
            <Input
              v-model="resetChannelId"
              class="w-32"
              data-testid="routing-reset-channel"
              :placeholder="t('routing.colChannel')"
              inputmode="numeric"
              autocomplete="off"
            />
            <Input
              v-model="resetAccountKey"
              class="w-56"
              data-testid="routing-reset-account"
              :placeholder="t('routing.colAccountKey')"
            />
            <Button
              type="submit"
              variant="outline"
              size="sm"
              data-testid="routing-reset-submit"
              :disabled="resetBusy || !resetAccountKey.trim() || !validChannelId"
            >
              {{ t('routing.accountWindowResetAction') }}
            </Button>
          </form>

          <!-- HYDRARGYUM_V1 D5(令① / V-006):生效行(DB 为准,跨重启) -->
          <div class="mt-5">
            <div class="text-sm font-medium">
              {{ t('routing.accountBlocksTitle') }}
            </div>
            <div class="mt-1 text-xs text-muted-foreground">
            </div>
          </div>
          <!-- BERKELIUM D8(令⑦):四相位互斥 —— 骨架(首载) → 错误 → 空 → 表体,
               禁「首载先闪暂无账户封锁」(旧形态 blocks=[] 无守卫)。 -->
          <TablePanelSkeleton
            v-if="blocksHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="blockPageSize"
            :toolbar="false"
          />
          <Empty v-else-if="blocksHandle.phase.value === 'error'">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty v-else-if="blocksHandle.phase.value === 'empty'">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="Inbox" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('routing.accountBlocksEmpty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <StackTable
            v-else
            :caption="t('routing.accountBlocksTitle')"
          >
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.num.cls" data-col-display="identity">{{ t('routing.colChannel') }}</TableHead>
                <TableHead :class="COL.text.cls" data-col-display="mono">{{ t('routing.colAccountKey') }}</TableHead>
                <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('routing.colBlockReason') }}</TableHead>
                <TableHead :class="COL.datetime.cls" data-col-display="metric">{{ t('routing.colBlockUntil') }}</TableHead>
                <TableHead :class="COL.action.cls" data-col-display="action">{{ t('routing.colAction') }}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow
                v-for="b in blocksPaged"
                :key="b.id"
                data-testid="routing-account-block-row"
              >
                <TableCell :class="COL.num.cls">
                  {{ b.channel_id }}
                </TableCell>
                <TableCell :class="COL.text.cls">
                  <TruncatedText :text="b.account_key" />
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <TruncatedText :text="b.reason_code" />
                </TableCell>
                <TableCell :class="COL.datetime.cls">
                  {{ b.blocked_until === null
                    ? t('routing.accountBlockPermanent')
                    : formatEpochSeconds(b.blocked_until) }}
                </TableCell>
                <TableCell :class="COL.action.cls">
                  <!-- WO-118 令②(业主改判):行内钮恢复文本风格(outline 解封;
                       MOSCOVIUM D9 图标形退役,改判留痕 = 任务书 D9)。 -->
                  <Button
                    variant="outline"
                    size="sm"
                    :disabled="resolveBusy === `${b.channel_id}/${b.account_key}`"
                    @click="() => void resolveBlock(b.channel_id, b.account_key)"
                  >
                    {{ t('routing.accountBlockResolve') }}
                  </Button>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <PagerBar class="mt-4" :page="blockPage" :page-size="blockPageSize" :total="blocksTotal" @update:page="(p: number) => (blockPage = p)"  @update:page-size="(s: number) => (blockPageSize = s)"/>

          <!-- HYDRARGYUM_V1 D5:本实例 TTL 冷却窗 —— 如实标注「重启即清」,
               把原先不可见的运行时状态变成可见事实(INV-2 最低要求) -->
          <div class="mt-4">
            <div class="text-sm font-medium">
              {{ t('routing.accountCoolingTitle') }}
            </div>
            <div class="mt-1 text-xs text-muted-foreground">
            </div>
            <div
              v-if="coolingWindows.length > 0"
              class="mt-2 flex flex-wrap gap-2"
              data-testid="routing-account-cooling"
            >
              <Badge
                v-for="c in coolingWindows"
                :key="`${c.channel_id}/${c.account_key}`"
                variant="outline"
              >
                {{ c.channel_id }} · {{ c.account_key }}
              </Badge>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>
            {{ t('routing.replayTitle') }}
          </CardTitle>
        </CardHeader>
        <CardContent class="relative">
          <form
            class="flex flex-wrap items-center gap-2"
            novalidate
            @submit.prevent="() => void runReplay()"
          >
            <Input
              v-model="replayRequestId"
              class="w-80 font-mono"
              data-testid="routing-replay-input"
              :placeholder="t('routing.replayPlaceholder')"
            />
            <Button
              type="submit"
              variant="outline"
              size="sm"
              data-testid="routing-replay-submit"
              :disabled="replayBusy || !replayRequestId.trim()"
            >
              {{ t('routing.replayAction') }}
            </Button>
          </form>
          <div
            v-if="replayRows !== null"
            class="mt-4"
          >
            <Empty
              v-if="replayRows.length === 0"
              class="py-6"
              data-testid="routing-replay-empty"
            >
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <MorphIcon :icon="Inbox" reducedMotion="user" />
                </EmptyMedia>
                <EmptyTitle>{{ t('routing.replayNoRows') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <StackTable
              v-else
              :caption="t('routing.replayTitle')"
              data-testid="routing-replay-table"
            >
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.num.cls" data-col-display="identity">#</TableHead>
                  <TableHead :class="COL.badge.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colLayer') }}</TableHead>
                  <TableHead :class="COL.badge.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colAction') }}</TableHead>
                  <TableHead :class="COL.badge.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colFailureClass') }}</TableHead>
                  <TableHead :class="COL.name.cls" data-col-display="metric" data-col-priority="secondary">{{ t('routing.colDetail') }}</TableHead>
                  <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('metrics.latency') }}</TableHead>
                </TableRow>
              </TableHeader><TableBody>
                <TableRow
                  v-for="(d, i) in replayRowsPaged"
                  :key="d.id"
                  data-testid="routing-replay-row"
                >
                  <TableCell :class="COL.num.cls">
                    {{ i + 1 }}
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <Badge variant="outline">{{ d.layer ?? EMPTY_VALUE }}</Badge>
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <TruncatedText :text="d.action ?? EMPTY_VALUE" />
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <TruncatedText :text="d.failure_class ?? EMPTY_VALUE" />
                  </TableCell>
                  <TableCell :class="COL.name.cls">
                    <TruncatedText :text="d.detail ?? EMPTY_VALUE" />
                  </TableCell>
                  <TableCell :class="COL.num.cls">
                    <LatencyCell :latency="d.elapsed_ms" />
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar class="mt-4" :page="replayPage" :page-size="replayPageSize" :total="replayTotal" @update:page="(p: number) => (replayPage = p)"  @update:page-size="(s: number) => (replayPageSize = s)"/>
          </div>
          <LoadingOverlay :active="replayBusy" />
        </CardContent>
      </Card>
    </template>

    <!-- 策略新建/编辑弹窗 -->
    <Dialog
      :open="policyDialogOpen"
      @update:open="(v: boolean) => (policyDialogOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>
            {{ policyEditing ? t('routing.policyEditTitle') : t('routing.policyCreateTitle') }}
          </DialogTitle>
        </DialogHeader>
        <div class="flex flex-col gap-3 text-sm">
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-policy-name">{{ t('routing.colName') }}</FieldLabel>
            <Input
              id="routing-policy-name"
              v-model="policyForm.name"
              data-testid="routing-policy-name"
            />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-policy-kind">{{ t('routing.colKind') }}</FieldLabel>
            <Select
              v-model="policyForm.kind"
            >
              <SelectTrigger
                id="routing-policy-kind"
                data-testid="routing-policy-kind"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="k in POLICY_KINDS"
                  :key="k.value"
                  :value="k.value"
                >
                  {{ t(k.labelKey) }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-policy-params">{{ t('routing.colParams') }}</FieldLabel>
            <Textarea
              id="routing-policy-params"
              v-model="policyForm.params"
              class="font-mono text-xs"
              data-testid="routing-policy-params"
              rows="4"
            />
          </div>
          <!-- BERKELIUM D3:开关行收编 SettingsSwitchRow(行级单源,PALLADIUM D5) -->
          <SettingsSwitchRow
            class="py-0"
            for-id="routing-policy-active"
            :label="t('routing.colActive')"
            :checked="policyForm.is_active"
            @update:checked="v => policyForm.is_active = v"
          />
        </div>
        <DialogFooter>
          <Button
            variant="outline"
            @click="policyDialogOpen = false"
          >
            {{ t('common.cancel') }}
          </Button>
          <Button
            data-testid="routing-policy-save"
            :disabled="policyBusy || policyForm.name.trim() === ''"
            @click="() => void savePolicy()"
          >
            {{ t('common.save') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 归因规则新建/编辑弹窗 -->
    <Dialog
      :open="ruleDialogOpen"
      @update:open="(v: boolean) => (ruleDialogOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <DialogTitle>
            {{ ruleEditing ? t('routing.ruleEditTitle') : t('routing.ruleCreateTitle') }}
          </DialogTitle>
        </DialogHeader>
        <div class="grid grid-cols-2 gap-3 text-sm">
          <div class="col-span-2 flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-name">{{ t('routing.colName') }}</FieldLabel>
            <Input
              id="routing-rule-name"
              v-model="ruleForm.name"
              data-testid="routing-rule-name"
            />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-priority">{{ t('routing.colPriority') }}</FieldLabel>
            <NumberInput
              id="routing-rule-priority"
              v-model="ruleForm.priority"
              data-testid="routing-rule-priority"
            />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-status">{{ t('routing.matchStatus') }}</FieldLabel>
            <Input
              id="routing-rule-status"
              v-model="ruleForm.match_status"
              data-testid="routing-rule-status"
              :placeholder="t('common.optional')"
              inputmode="numeric"
              autocomplete="off"
            />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-code">{{ t('routing.matchCode') }}</FieldLabel>
            <Input
              id="routing-rule-code"
              v-model="ruleForm.match_code"
              data-testid="routing-rule-code"
              :placeholder="t('common.optional')"
            />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-keyword">{{ t('routing.matchKeyword') }}</FieldLabel>
            <Input
              id="routing-rule-keyword"
              v-model="ruleForm.match_keyword"
              data-testid="routing-rule-keyword"
              :placeholder="t('common.optional')"
            />
          </div>
          <div class="col-span-2 flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-class">{{ t('routing.colFailureClass') }}</FieldLabel>
            <Select v-model="ruleForm.failure_class">
              <SelectTrigger
                id="routing-rule-class"
                data-testid="routing-rule-class"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="c in FAILURE_CLASSES"
                  :key="c"
                  :value="c"
                >
                  {{ c }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
          <!-- HYDRARGYUM_V1 D6d(令③ / 审计 V-009/V-015):三输出列 -->
          <div class="col-span-2 flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-stable-code">{{ t('routing.ruleStableCode') }}</FieldLabel>
            <Input
              id="routing-rule-stable-code"
              v-model="ruleForm.stable_code"
              data-testid="routing-rule-stable-code"
              :placeholder="t('routing.ruleStableCodePlaceholder')"
              autocomplete="off"
            />
          </div>
          <div class="col-span-2 flex flex-col gap-1.5">
            <FieldLabel for="routing-rule-message">{{ t('routing.ruleMessageOverride') }}</FieldLabel>
            <Textarea
              id="routing-rule-message"
              v-model="ruleForm.message_override"
              data-testid="routing-rule-message"
              :placeholder="t('routing.ruleMessageOverridePlaceholder')"
            />
          </div>
          <SettingsSwitchRow
            class="col-span-2 py-0"
            for-id="routing-rule-client-visible"
            :label="t('routing.ruleClientVisible')"
            :checked="ruleForm.client_visible"
            @update:checked="v => ruleForm.client_visible = v"
          />
          <FieldDescription class="col-span-2">
          </FieldDescription>
          <SettingsSwitchRow
            class="col-span-2 py-0"
            for-id="routing-rule-active"
            :label="t('routing.colActive')"
            :checked="ruleForm.is_active"
            @update:checked="v => ruleForm.is_active = v"
          />
        </div>
        <DialogFooter>
          <Button
            variant="outline"
            @click="ruleDialogOpen = false"
          >
            {{ t('common.cancel') }}
          </Button>
          <Button
            data-testid="routing-rule-save"
            :disabled="ruleBusy"
            @click="() => void saveRule()"
          >
            {{ t('common.save') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </div>
</template>
