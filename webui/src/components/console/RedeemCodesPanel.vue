<script setup lang="ts">
import { useTimeoutFn } from '@vueuse/core'
/**
 * 兑换码管理(PRISM_V1 D6;SPECTRUM_V1 D4 治理):
 * - 生成(明码直接返回,另可随时经行操作回看)/ 列表(遮蔽展示 + 状态筛选 + 分页);
 * - 启停 = 行内受控 Switch(busy 防连点 + 快照就地;已核销亦可操作);
 * - 行操作入 DropdownMenu(查看明文 / 删除);查看走 reveal 端点 +
 *   KeyPlaintextDialog(WO-123 令⑥:与 API 密钥查看弹层同构);
 * - 批量勾选(useBatchSelection + BatchToolbar,全行可选;
 *   逐项结果行级更新,零整表重取,ZENITH D1);
 * - 空态统一 ui/Empty + 错误/空双分;刷新 LoadingOverlay(V-D5-6)。
 */
import { Check, Copy, EllipsisVertical, Eye, Plus, Ticket, Trash, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { batchApi, redeemCodesApi } from '@/api'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import type { BatchOp, BatchResult, RedeemCodeDto } from '@/api'
import { needsBackpage } from '@/lib/list'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { lang as currentLocale, t, type MessageKey } from '@/locales'
import { LoadingButton, LoadingOverlay, StatCards } from '@/lib/components'
import { PagerBar, FilterBar } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { BatchToolbar } from '@/lib/components'
import { KeyPlaintextDialog } from '@/lib/components'
import { NumberInput } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { BatchRowCheckbox } from '@/lib/components'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { FieldLabel } from '@/components/ui/field'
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
import { Textarea } from '@/components/ui/textarea'
import { formatDateTime , EMPTY_VALUE} from '@/lib/format'
import { COPY_RESET_MS, copyText } from '@/lib/copy'
import { formatUsd } from '@/lib/money'
import { formatQty } from '@/lib/number'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { useUiStore } from '@/stores/ui'

const ui = useUiStore()
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const filterStatus = ref<'all' | 'unused' | 'used' | 'inactive'>('all')

const listHandle = useAsyncData(signal => redeemCodesApi.redeemCodes({
  status: filterStatus.value === 'all' ? undefined : filterStatus.value,
  page: page.value,
  pageSize: pageSize.value,
  signal,
}), { arrayKey: 'redeem_codes' })
const statsHandle = useAsyncData(signal => redeemCodesApi.redeemCodeStats(signal))
const statsItems = computed(() => {
  const stats = statsHandle.data.value
  return stats ? [
    { label: t('redeemCodes.statsTotal'), value: formatQty(stats.total) },
    { label: t('redeemCodes.statsUsed'), value: formatQty(stats.used) },
    { label: t('redeemCodes.statsUnused'), value: formatQty(stats.unused) },
    { label: t('redeemCodes.statsInactive'), value: formatQty(stats.inactive) },
  ] : []
})

async function refreshStats(): Promise<void> {
  // 首载无数据时 run 复用在途请求，须等其落定再发写后新读。
  if (!statsHandle.loadedOnce.value) await statsHandle.run()
  await statsHandle.run()
}

function reload() {
  void listHandle.run()
}

watch(pageSize, () => {
  page.value = 1
  reload()
})

function onFilterStatus(v: 'all' | 'unused' | 'used' | 'inactive') {
  filterStatus.value = v
  page.value = 1
  reload()
}

const codes = computed(() => listHandle.data.value?.redeem_codes ?? [])
const total = computed(() => listHandle.data.value?.total ?? 0)

// ── 核销明细(WO-127 批4 U4-3 令⑯:点兑换人格开,懒加载该码全部分页记录)──
const claimsOpen = ref(false)
const claimsTarget = ref<RedeemCodeDto | null>(null)
const claimsPage = ref(1)
// V119 单一事实源:页宽直连全局偏好(与主列表同律;禁本地副本/禁 persist-page-size=false 第四枚)
const claimsPageSize = computed({
  get: () => ui.listPageSize,
  set: v => { ui.listPageSize = v },
})
const claimsHandle = useAsyncData(
  signal => redeemCodesApi.redeemCodeClaims(claimsTarget.value!.id, claimsPage.value, claimsPageSize.value, signal),
  { immediate: false, arrayKey: 'claims' },
)
const claimsRows = computed(() => claimsHandle.data.value?.claims ?? [])
const claimsTotal = computed(() => claimsHandle.data.value?.total ?? 0)

function openClaims(c: RedeemCodeDto): void {
  claimsTarget.value = c
  // 上一码的记录不得残留(UsersPanel 钱包明细同律:开盒先清句柄数据)
  claimsHandle.data.value = null
  claimsPage.value = 1
  claimsOpen.value = true
  void claimsHandle.run()
}

function onClaimsPageSize(): void {
  // 页宽变更 = 归 1 + 重取(载荷经 v-model:page-size 写回;CT-13b 禁箭头字面量)
  claimsPage.value = 1
  void claimsHandle.run()
}

function statusVariant(s: RedeemCodeDto['status']): 'default' | 'secondary' | 'outline' {
  return s === 'used' ? 'secondary' : s === 'inactive' ? 'outline' : 'default'
}

// ── 批量域(CREST_V1 D2:无限制启停/删除,已核销行可选)──
const batch = useBatchSelection(
  () => codes.value.map(c => c.id),
  () => codes.value.map(c => c.id),
)

// 数据变化后清理失效选择(翻页/筛选/逐项更新)
watch(codes, () => batch.syncVisible())
const batchBusy = ref(false)
const { ask } = useConfirm()

function dropRow(id: number, backpage = true): void {
  listHandle.removeItem<RedeemCodeDto>(item => item.id === id)
  const d = listHandle.data.value
  if (!d) return
  listHandle.data.value = { ...d, total: Math.max(0, d.total - 1) }
  if (backpage)
    maybeBackpage()
}

/** PINNACLE_V1 D5·V3:删空当前页且非首页 → 回退一页(导航语义);批量统一一次 */
function maybeBackpage() {
  const d = listHandle.data.value
  if (d && needsBackpage(d.redeem_codes.length, page.value)) {
    page.value -= 1
    reload()
  }
}

async function runBatch(op: BatchOp): Promise<void> {
  const ids = [...batch.selected.value]
  if (ids.length === 0) return
  const ok = await ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r: BatchResult = await batchApi.batch('redeem-codes', ids, op)
    notifyBatchResult(r)
    // ZENITH D1:逐项行级更新(删除移行/启停就地换 status),零整表重取
    for (const item of r.results) {
      if (!item.ok) {
        notifyErrorText(batchErrorLabel(item.id, item.error))
        continue
      }
      if (op === 'delete') {
        dropRow(Number(item.id), false)
      }
      else {
        listHandle.patchItem<RedeemCodeDto>(
          row => row.id === Number(item.id),
          // CREST_V1 D2:已核销行状态位翻转后仍显示「已核销」(核销事实优先)
          row => ({ ...row, is_active: op === 'enable', status: row.status === 'used' ? 'used' : (op === 'enable' ? 'unused' : 'inactive') }),
        )
      }
    }
    batch.clear()
    void refreshStats()
    if (op === 'delete')
      maybeBackpage()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

// ── 批量复制(MOSCOVIUM_V1 D6,WO-114 令⑥:勾选 → 批量复制明文,方便粘贴
// 到发卡平台)。复用已审计单条 reveal 通道(上限 100,Q-4),任一条失败即
// fail-closed 不复制(避免半批明文外发);成功 join 换行 → lib/copy 单源。──
const BATCH_COPY_LIMIT = 100

async function copySelected(): Promise<void> {
  const ids = [...batch.selected.value]
  if (ids.length === 0) return
  if (ids.length > BATCH_COPY_LIMIT) {
    notifyErrorText(t('redeemCodes.batchCopyLimit', { n: BATCH_COPY_LIMIT }))
    return
  }
  batchBusy.value = true
  try {
    const lines: string[] = []
    for (const raw of ids) {
      const id = Number(raw)
      const res = await redeemCodesApi.revealRedeemCode(id)
      lines.push(res.code)
    }
    await copyText(lines.join('\n'))
    // 复制非破坏性:保留选择(可重复复制/换平台再贴)
  }
  catch (e) {
    // fail-closed:任一条 reveal 失败 ⇒ 零明文落剪贴板,报错即止
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

// ── 行内启停(SPECTRUM D4:按钮 → 受控 Switch;已核销锁定)──
const statusBusy = ref<number | null>(null)

async function setActive(c: RedeemCodeDto, active: boolean): Promise<void> {
  statusBusy.value = c.id
  try {
    // NEXUS_V1 D1:信封快照(TY-03 键由类型钉死) + is_active 请求意图(兑换码状态轴非布尔,仍以 updated.status 为准)
    const updated = await redeemCodesApi.updateRedeemCode(c.id, active)
    await listHandle.applySnapshot<RedeemCodeDto>(
      item => item.id === c.id,
      () => updated,
    )
    // PINNACLE_V1 D5·V5:新状态脱离当前筛选集 → 移行 + total 递减(筛选与行状态一致,免假象「筛选坏了」)
    { const d = listHandle.data.value
      if (d && filterStatus.value !== 'all' && updated.status !== filterStatus.value) {
        listHandle.removeItem<RedeemCodeDto>(item => item.id === c.id)
        listHandle.data.value = { ...listHandle.data.value!, total: Math.max(0, d.total - 1) }
      } }
    void refreshStats()
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    statusBusy.value = null
  }
}

// ── 明文查看(reveal 端点 + KeyPlaintextDialog,WO-123 令⑥)──
const revealOpen = ref(false)
const revealCode = ref('')
const revealBusy = ref<number | null>(null)

async function reveal(c: RedeemCodeDto): Promise<void> {
  revealBusy.value = c.id
  try {
    const res = await redeemCodesApi.revealRedeemCode(c.id)
    revealCode.value = res.code
    revealOpen.value = true
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    revealBusy.value = null
  }
}

async function remove(c: RedeemCodeDto): Promise<void> {
  const ok = await ask({
    title: t('redeemCodes.deleteConfirmTitle'),
    body: t('redeemCodes.deleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await redeemCodesApi.deleteRedeemCode(c.id)
    dropRow(c.id)
    void refreshStats()
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

// ── 生成(明码一次性返回;复制全部后由管理员线下分发)──
const createOpen = ref(false)
// STACK_V1 FM-10:数值轨 = `app/NumberInput` ⇒ 值即 number(undefined = 空输入,按 0 走既有守卫)
const createCount = ref<number | undefined>(10)
const createValue = ref<number | undefined>(1)
// UNBIQUADIUM D7(WO-122 令⑦):每码可兑次数上限(1 = 单兑旧行为;同码同用户仍限一次)
const createMaxUses = ref<number | undefined>(1)
const createMemo = ref('')
const submitting = ref(false)

const issuedOpen = ref(false)
const issuedCodes = ref<string[]>([])
const copied = ref(false)
// HS-08:复位计时器随作用域停表(旧形态页面离开后还会写已卸载的 ref)
const copyReset = useTimeoutFn(() => (copied.value = false), COPY_RESET_MS, { immediate: false })

async function submitCreate(): Promise<void> {
  const count = createCount.value ?? 0
  const value = createValue.value ?? 0
  if (!Number.isInteger(count) || count < 1 || count > 500) {
    notifyErrorText(t('redeemCodes.invalidCount'))
    return
  }
  if (!Number.isFinite(value) || value <= 0) {
    notifyErrorText(t('redeemCodes.invalidValue'))
    return
  }
  const maxUses = createMaxUses.value ?? 1
  if (!Number.isInteger(maxUses) || maxUses < 1 || maxUses > 100000) {
    notifyErrorText(t('redeemCodes.invalidMaxUses'))
    return
  }
  submitting.value = true
  try {
    const res = await redeemCodesApi.createRedeemCodes({
      count,
      value,
      max_uses: maxUses,
      memo: createMemo.value.trim() || undefined,
    })
    issuedCodes.value = res.codes
    issuedOpen.value = true
    createOpen.value = false
    notifySuccess('common.createSuccess')
    void refreshStats()
    // SPECTRUM D5 exempt(承 ZENITH D1 豁免):生成行不回传快照,需一次整表重取
    // (LoadingOverlay 在途反馈,SPECTRUM V-D5-6)
    reload()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    submitting.value = false
  }
}

async function copyAllIssued(): Promise<void> {
  // CLARITY_V1 D4:剪贴板写入与反馈单源(自定义失败文案 `redeemCodes.copyFailed` 保留)
  if (await copyText(issuedCodes.value.join('\n'), { failKey: 'redeemCodes.copyFailed' })) {
    copied.value = true
    copyReset.start()
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <Card data-testid="redeem-code-stats">
      <CardHeader>
        <CardTitle>{{ t('redeemCodes.statsScope') }}</CardTitle>
      </CardHeader>
      <CardContent class="relative">
        <LoadingOverlay :active="statsHandle.loadedOnce.value && statsHandle.loading.value" />
        <StatCards
          v-if="statsHandle.phase.value !== 'error'"
          :items="statsItems"
          :loading="statsHandle.phase.value === 'loading'"
          :skeleton-count="statsItems.length || 4"
        />
        <Empty v-else>
          <EmptyHeader>
            <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      </CardContent>
    </Card>
    <!-- UNHEXBIUM W1(令①):筛选 → 动作(旧形态动作排在筛选之前且同挤 CardAction) -->
    <Card>
      <CardContent class="flex flex-col gap-4 pt-6">
        <!-- PRISM_V1 D12:状态显式值,不用 placeholder 表达 -->
        <FilterBar>
          <Select
            :model-value="filterStatus"
            @update:model-value="(v) => onFilterStatus(v as typeof filterStatus)"
          >
            <SelectTrigger
              class="w-full sm:w-36"
              :aria-label="t('redeemCodes.filterStatus')"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">
                {{ t('redeemCodes.statusAll') }}
              </SelectItem>
              <SelectItem value="unused">
                {{ t('redeemCodes.statusUnused') }}
              </SelectItem>
              <SelectItem value="used">
                {{ t('redeemCodes.statusUsed') }}
              </SelectItem>
              <SelectItem value="inactive">
                {{ t('redeemCodes.statusInactive') }}
              </SelectItem>
            </SelectContent>
          </Select>
          <template #actions>
            <Button @click="createOpen = true">
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('redeemCodes.generateAction') }}
            </Button>
          </template>
        </FilterBar>
        <!-- 批量条(BatchToolbar 纪律:表格上方、loading/Empty 分支之外,仅按列表非空显隐) -->
        <BatchToolbar
          v-if="codes.length > 0"
          :count="batch.count.value"
          :busy="batchBusy"
          copyable
          @action="runBatch"
          @clear="batch.clear()"
          @copy="copySelected"
        />
        <div class="relative">
          <div
            v-if="listHandle.phase.value === 'loading'"
            class="flex flex-col gap-2"
          >
            <Skeleton
              v-for="i in 4"
              :key="i"
              class="h-10"
            />
          </div>
          <!-- SPECTRUM D7:错误/空双分(UNTRITRIUM 批2 令⑦:错误态零重试钮) -->
          <Empty
            v-else-if="listHandle.error.value"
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
            v-else-if="codes.length === 0"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="Ticket" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('redeemCodes.empty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <StackTable
            v-else
          >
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
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('redeemCodes.columnCode') }}</TableHead>
                <TableHead :class="COL.badge.cls">{{ t('common.status') }}</TableHead>
                <TableHead :class="COL.num.cls">
                  {{ t('redeemCodes.columnValue') }}
                </TableHead>
                <!-- m01 [iii]:卡片档(容器 < 46rem)datetime 裸文本半宽格(105px)装不下
                     19 字时间戳墨宽(157px)⇒ 卡片档独占整行(multi,226px 全宽);
                     表格档 ≥46rem = w-44 档(176px)本就装得下,多档在表格档零扰动。 -->
                <TableHead :class="COL.name.cls">{{ t('redeemCodes.columnUser') }}</TableHead>
                <TableHead :class="COL.datetime.cls" data-col-display="multi" data-col-priority="secondary">{{ t('redeemCodes.columnRedeemed') }}</TableHead>
                <TableHead :class="COL.datetime.cls" data-col-display="multi" data-col-priority="secondary">{{ t('common.createdAt') }}</TableHead>
                <TableHead :class="COL.action.cls" />
              </TableRow>
            </TableHeader><TableBody>
              <!-- NEXUS_V2 D7:行级 v-memo,勾选切换只重渲染受影响行(性能契约) -->
              <!-- 批5/O-99:选择依赖移入 BatchRowCheckbox(键级响应式),行 memo 免选择依赖 ⇒ toggleAll 零整表 re-patch -->
              <TableRow
                v-for="c in codes"
                :key="c.id"
                v-memo="[c, currentLocale, statusBusy === c.id, batchBusy]"
              >
                <TableCell :class="COL.check.cls" @click.stop>
                  <!-- CREST_V1 D2:全行可选(已核销锁定守卫随「随意启停/删除」退役) -->
                  <BatchRowCheckbox
                    :ids="batch.selected.value"
                    :id="c.id"
                    :label="c.code"
                    @toggle="batch.toggle(c.id)"
                  />
                </TableCell>
                <TableCell :class="[COL.name.cls, 'font-mono']">
                  <TruncatedText :text="c.code" />
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <Badge :variant="statusVariant(c.status)">
                    {{ t(`redeemCodes.status.${c.status}` as MessageKey) }}
                  </Badge>
                </TableCell>
                <TableCell :class="COL.num.cls">
                  <div class="flex flex-col leading-tight">
                    <span>{{ formatUsd(c.value) }}</span>
                    <!-- UNBIQUADIUM D7(令⑦):核销进度(uses / max_uses;宽度预算内并入面额格) -->
                    <span class="text-2xs text-muted-foreground tabular-nums" data-testid="redeem-uses">{{ c.uses }} / {{ c.max_uses }}</span>
                  </div>
                </TableCell>
                <TableCell :class="COL.name.cls">
                  <!-- WO-127 批4 U4-3(令⑯):兑换人格开核销明细(懒加载全部记录);
                       多次核销附「+N」计数提示(uses 计数行上已有,零新增请求)。 -->
                  <Button
                    v-if="c.redeemed_at !== null"
                    variant="ghost"
                    size="sm"
                    class="h-auto max-w-full gap-1 px-1 font-normal text-foreground"
                    data-testid="redeem-claims-trigger"
                    :aria-label="t('redeemCodes.claimsTitle')"
                    @click="openClaims(c)"
                  >
                    <TruncatedText :text="c.redeemed_by_username || c.redeemed_by || t('redeemCodes.userDeleted')" />
                    <span
                      v-if="c.uses > 1"
                      class="shrink-0 text-2xs text-muted-foreground tabular-nums"
                      data-testid="redeem-claims-count"
                    >+{{ c.uses - 1 }}</span>
                  </Button>
                  <TruncatedText v-else :text="EMPTY_VALUE" />
                </TableCell>
                <TableCell
                  :class="COL.datetime.cls"
                  class="text-muted-foreground"
                >
                  {{ c.redeemed_at !== null ? formatDateTime(c.redeemed_at) : EMPTY_VALUE }}
                </TableCell>
                <TableCell
                  :class="COL.datetime.cls"
                  class="text-muted-foreground"
                >
                  {{ formatDateTime(c.created_at) }}
                </TableCell>
                <TableCell
                  :class="COL.action.cls"

                  @click.stop
                >
                  <div class="flex items-center justify-end gap-2">
                    <!-- CREST_V1 D2:启停 = 受控 Switch(无限制,已核销亦可操作) -->
                    <Switch
                      :model-value="c.is_active"
                      :disabled="statusBusy === c.id || batchBusy"
                      :aria-label="t('common.status')"
                      @update:model-value="(v: boolean) => setActive(c, v)"
                    />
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
                      <DropdownMenuContent
                        align="end"
                        class="w-44"
                      >
                        <DropdownMenuItem @click="reveal(c)">
                          <!-- WO-123 令⑥:查看图标与 API 密钥页行操作同款(Eye) -->
                          <MorphIcon :icon="Eye" reducedMotion="user" data-icon="inline-start" />
                          {{ t('redeemCodes.viewAction') }}
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem
                          class="text-destructive focus:text-destructive"
                          @click="remove(c)"
                        >
                          <MorphIcon :icon="Trash" reducedMotion="user" data-icon="inline-start" />
                          {{ t('common.delete') }}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </div>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <LoadingOverlay :active="listHandle.loadedOnce.value && listHandle.loading.value" />
        </div>
        <PagerBar
          v-model:page="page"
          v-model:page-size="pageSize"
          :total="total"
          @update:page="reload"
          
        />
      </CardContent>
    </Card>

    <!-- 核销明细 Dialog(WO-127 批4 U4-3 令⑯):该码全部核销记录(时间序正排,
         服务端分页懒加载;已删除用户显示「使用者已删除」,核销事实不消失) -->
    <Dialog
      :open="claimsOpen"
      @update:open="(v: boolean) => (claimsOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('redeemCodes.claimsTitle') }}</DialogTitle>
          <DialogDescription>{{ claimsTarget?.code }}</DialogDescription>
        </DialogHeader>
        <div class="relative">
          <LoadingOverlay :active="claimsHandle.loadedOnce.value && claimsHandle.loading.value" />
          <StackTable :empty="claimsRows.length === 0 && claimsHandle.phase.value === 'empty'">
            <template #empty>
              <Empty class="py-8">
                <EmptyHeader>
                  <EmptyTitle>{{ t('redeemCodes.claimsEmpty') }}</EmptyTitle>
                </EmptyHeader>
              </Empty>
            </template>
            <TableHeader>
              <TableRow>
                <!-- NB-02a:核销人 = 行身份列(人/时/额三列;UsersPanel 钱包明细同律) -->
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('redeemCodes.columnUser') }}</TableHead>
                <TableHead :class="COL.datetime.cls">{{ t('redeemCodes.columnRedeemed') }}</TableHead>
                <TableHead :class="COL.num.cls">{{ t('redeemCodes.columnValue') }}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow v-for="claim in claimsRows" :key="claim.id">
                <TableCell :class="COL.name.cls">
                  <TruncatedText :text="claim.username || claim.user_id || t('redeemCodes.userDeleted')" />
                </TableCell>
                <TableCell :class="COL.datetime.cls" class="text-muted-foreground">
                  {{ formatDateTime(claim.redeemed_at) }}
                </TableCell>
                <TableCell :class="COL.num.cls">{{ formatUsd(claim.value) }}</TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
        </div>
        <PagerBar
          v-model:page="claimsPage"
          v-model:page-size="claimsPageSize"
          :total="claimsTotal"
          @update:page="claimsHandle.run()"
          @update:page-size="onClaimsPageSize"
        />
      </DialogContent>
    </Dialog>

    <!-- 生成表单 -->
    <Dialog
      :open="createOpen"
      @update:open="(v: boolean) => (createOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('redeemCodes.generateTitle') }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitCreate"
        >
          <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div class="flex flex-col gap-1.5">
              <FieldLabel for="redeem-count">{{ t('redeemCodes.fieldCount') }}</FieldLabel>
              <NumberInput
                id="redeem-count"
                v-model="createCount"
                :min="1"
                :max="500"
                class="tabular-nums"
              />
            </div>
            <div class="flex flex-col gap-1.5">
              <FieldLabel for="redeem-value">{{ t('redeemCodes.fieldValue') }}</FieldLabel>
              <NumberInput
                id="redeem-value"
                v-model="createValue"
                :min="0.01"
                :step="0.01"
                class="tabular-nums"
              />
            </div>
            <div class="flex flex-col gap-1.5">
              <FieldLabel for="redeem-max-uses">{{ t('redeemCodes.fieldMaxUses') }}</FieldLabel>
              <NumberInput
                id="redeem-max-uses"
                v-model="createMaxUses"
                :min="1"
                :step="1"
                class="tabular-nums"
              />
            </div>
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="redeem-memo">{{ t('redeemCodes.fieldMemo') }}</FieldLabel>
            <Textarea
              id="redeem-memo"
              v-model="createMemo"
              :placeholder="t('redeemCodes.memoPlaceholder')"
              :rows="2"
            />
          </div>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            @click="createOpen = false"
          >
            {{ t('common.cancel') }}
          </Button>
          <LoadingButton
            type="submit"
            :loading="submitting"
          >
            {{ t('redeemCodes.generateAction') }}
          </LoadingButton>
        </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- 明文回看(WO-123 令⑥:与 API 密钥查看弹层同构 = KeyPlaintextDialog 单载体;
         掩码/复制双钮设计退役) -->
    <KeyPlaintextDialog
      :open="revealOpen"
      :title="t('redeemCodes.revealTitle')"
      :value="revealCode"
      @update:open="(v: boolean) => (revealOpen = v)"
    />

    <!-- 生成结果(明码唯一出口;复制后线下分发) -->
    <Dialog
      :open="issuedOpen"
      @update:open="(v: boolean) => (issuedOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('redeemCodes.issuedTitle', { count: issuedCodes.length }) }}</DialogTitle>
        </DialogHeader>
        <Textarea
          :model-value="issuedCodes.join('\n')"
          readonly
          :aria-label="t('nav.adminRedeemCodes')"
          :rows="Math.min(10, issuedCodes.length + 1)"
          class="font-mono text-xs"
        />
        <DialogFooter>
          <Button
            variant="outline"
            @click="copyAllIssued"
          >
            <!-- PROMETHIUM_V1 D9:单实例 MorphIcon 形态过渡(Copy ⇄ Check spring 变形) -->
            <MorphIcon
              :icon="copied ? Check : Copy"
              reducedMotion="user"
            />
            {{ copied ? t('redeemCodes.copied') : t('redeemCodes.copyAll') }}
          </Button>
          <Button @click="issuedOpen = false">
            {{ t('common.close') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </div>
</template>
