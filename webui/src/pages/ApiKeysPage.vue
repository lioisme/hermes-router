<script setup lang="ts">
import { Eye, Gauge, KeyRound, Loader2, Network, Pencil, Plus, RotateCw, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref } from 'vue'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { keysApi, mergeToggleSnapshot } from '@/api'
import type { ApiKeyDto } from '@/api'
// LUMEN_V1 D4(要求③)+ RHODIUM_V1 D7(要求⑦):接入面读公开配置快照
// (腿清单 + 线路全集),测速探针与分档单源 `lib/probe.ts`。
import { usePublicConfigStore } from '@/stores/public-config'
import {
  PROBE_TONE_CLASS,
  probeFailureOf,
  probeLine,
  probeToneOf,
  type LineProbe,
  type ProbeFailure,
} from '@/lib/domain/probe'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { t } from '@/locales'
import { KeyPlaintextDialog } from '@/lib/components'
import { LoadingOverlay } from '@/lib/components'
import { PageHeader } from '@/lib/components'
// ⚠ 模板内组件缺 import = vue-tsc 零覆盖(LUMEN 期同一盲区),判据只能是真挂载断言。
import { TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Checkbox } from '@/components/ui/checkbox'
import { FieldLabel } from '@/components/ui/field'
import { TablePanelSkeleton } from '@/lib/components'
import { Skeleton } from '@/components/ui/skeleton'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { BatchToolbar, MobileCard, MobileCardField, MobileCardList, PagerBar, RowActions, StackTable } from '@/lib/components'
import { Switch } from '@/components/ui/switch'
import { formatDateTime , EMPTY_VALUE} from '@/lib/format'
import { CopyableValue } from '@/lib/components'
import { formatNumber } from '@/lib/money'
// ZENITH D1:创建行按服务端同径名称序(name)原位插入
import { insertSorted, replaceInSortedList } from '@/lib/list'
import { useUiStore } from '@/stores/ui'
import { DIALOG_WIDTH } from '@/lib/dialog'

const config = usePublicConfigStore()
const ui = useUiStore()

/** PORTAL_V1 §6.2:sk- 密钥全生命周期 + 配额(x/N)+ 本人回看(reveal) */
const keysHandle = useAsyncData(signal => keysApi.list(signal), { arrayKey: 'keys' })
const keysPage = computed(() => keysHandle.data.value)
const keysAll = computed(() => keysPage.value?.keys ?? [])
// WO-123 令⑨:表接分页器(列表受 max_api_keys_per_user 封顶 = 客户端分页足够)
const keyPage = ref(1)
const keyPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; keyPage.value = 1 } })
const keys = computed(() => keysAll.value.slice((keyPage.value - 1) * keyPageSize.value, keyPage.value * keyPageSize.value))
const quotaLabel = computed(() => {
  const p = keysPage.value
  if (!p) return ''
  return t('keys.quota', { used: formatNumber(p.used), limit: formatNumber(p.limit) })
})

/**
 * LUMEN_V1 D4(业主要求③):接入示例逐腿自证 —— 路径与**请求体样例**全出自
 * `GET /public/config` 的 `ingress[]`(后端 `INGRESS_LEGS` 单源,与路由装配同一张表)。
 * 本件因此零协议名、零路径、零方言形状字面量:新增一条腿 = 前端零改动即出现在卡上。
 *
 * STRATUM_V1 D7(业主要求⑥):样例改 `computed` 一次求值(旧形态在模板里逐次重算),
 * 并给每腿一个由服务端数据派生的标签(协议 wire 名;图片腿无协议 ⇒ 取端点名)。
 */

// ---- PROTACTINIUM_V1 D7(令⑧;PALLADIUM V84 改判反转):行内主入口 = 「查看密钥」
// (Eye);「复制」动作整链收敛进弹层(框内复制钮一次显式意图,THORIUM V-ICON-MORPH
// 变形反馈随迁)。明文生命周期不变:reveal 现取、关闭即离态(V84 语义保留)。
// 三条旧违规仍然禁止:① 行内双入口一件事;② 明文驻留组件态;③ 两份明文载体。----
const keyView = ref<{ title: string, description: string, value: string | null } | null>(null)
const keyViewBusy = ref(false)
/** 在途查看的行(busy 单实例三元变形:Eye ⇄ Loader2 旋转) */
const keyViewBusyId = ref<number | null>(null)

function closeKeyView(): void {
  // V84:关闭即让明文离开组件态(不是「藏起来」,是「不再持有」)
  keyView.value = null
}

async function openRowKey(k: ApiKeyDto): Promise<void> {
  keyView.value = {
    title: t('keys.plaintextTitle'),
    description: t('keys.plaintextBody', { name: k.name }),
    value: null,
  }
  keyViewBusyId.value = k.id
  keyViewBusy.value = true
  try {
    const plain = await keysApi.reveal(k.id)
    if (keyView.value) keyView.value = { ...keyView.value, value: plain }
  }
  catch (err) {
    // 取不到就不呈现、不谎称可复制(复制钮在无值时禁用);失败已由归一吐司告知
    notifyError(err)
    closeKeyView()
  }
  finally {
    keyViewBusy.value = false
    keyViewBusyId.value = null
  }
}

// ---- PALLADIUM_V1 D2(业主要求②):线路测速 = **一枚统一钮顺序遍历全部线路** + **失败分态**。
// 旧形态三处病:① 探针把网关 Base URL(含 `/v1`)当 origin 拼健康腿 ⇒ 恒 404 ⇒ 「全部失败」;
// ② 异源用 cors ⇒ `TypeError` 直接判死;③ 旧实现把「不可达 / 同源非 2xx / 浏览器禁读」
// 压成同一句吐司 ⇒ 用户无法分辨线路到底是否可用。现按态出词(V59 零位移:只写固定宽槽)。
// 顺序非并发 —— 并发共用连接池会让逐线 `ms` 互相污染(IRIDIUM_V1 D2 原语)。----
const probingAll = ref(false)
/**
 * CHROMIUM_V1 D10(业主 R5「测速时第一个 Base URL 的横线消失、其余直接显示速度」)——
 * **根因不是颜色也不是文案,是结果没有轮次概念**:旧形态结果只按 URL 存值,
 * 一轮里只有「当前在途那一行」被清空,其余行留着**上一轮**的旧 ms ⇒ 同屏各行为不同态。
 *
 * 现:结果记 `{round, value}`,开跑即递增轮次 ⇒ 旧轮条目立刻全部失配
 * ⇒ **全部行同一刻回到破折号**,随后逐行落到本轮结果(根除「第一个在变、其余不动」)。
 * 「当前在途行」这个特例随之消失,呈现态由三降二。
 */
const probeRound = ref(0)
/** 线路 → 该轮结果(旧轮条目一律视为未测;失败态具名,禁合并呈现) */
const probeResults = ref<Record<string, { round: number, value: LineProbe | ProbeFailure }>>({})

/** 只认**本轮**结果 —— 旧轮 = 未测(单点谓词,`probeText` 与 `probeClass` 同吃)。 */
function probeEntryOf(url: string): LineProbe | ProbeFailure | null {
  const e = probeResults.value[url]
  return e && e.round === probeRound.value ? e.value : null
}

async function probeAll(): Promise<void> {
  if (probingAll.value) return
  probingAll.value = true
  const round = probeRound.value + 1
  probeRound.value = round
  let failed = 0
  try {
    for (const url of config.gatewayBaseUrls) {
      try {
        const value = await probeLine(url)
        probeResults.value = { ...probeResults.value, [url]: { round, value } }
      }
      catch (err) {
        probeResults.value = { ...probeResults.value, [url]: { round, value: probeFailureOf(err) } }
        failed += 1
      }
    }
  }
  finally {
    probingAll.value = false
    // 一轮一次反馈(逐线弹吐司 = 六条线路六枚吐司,本身就是遮挡与噪声;V12 的「必有反馈」按轮计)。
    // 计数进文案:「N 条未测出」比一句无主语的「测速失败」可行动。
    if (failed > 0) notifyErrorText(t('keys.ingressProbeFailedCount', { n: formatNumber(failed) }))
  }
}

/** 槽位文本(恒占位):本轮未测 = 破折号(**含在途**,与其余行同态),失败 = 具名态。
 *  TITANIUM_V1 D5b(业主要求⑤ + ADR-T2):成功态**恒显唯一速度值** = 总耗时(V109)。
 *  出词单源 = 词典键 `keys.ingressProbeSpeed`(毫秒数 + 单位随该键,跨语不变,已入
 *  ZH_INVARIANT_KEYS;模板内禁手拼单位)。 */
function probeText(url: string): string {
  const r = probeEntryOf(url)
  if (!r) return EMPTY_VALUE
  if (r === 'unreachable') return t('keys.ingressProbeUnreachable')
  if (r === 'bad_response') return t('keys.ingressProbeBadResponse')
  return t('keys.ingressProbeSpeed', { ms: r.totalMs })
}

/** RUTHENIUM_V1 D2/V89:槽位语义色 —— 分档与映射单源在 `lib/probe.ts`,行内零阈值零色表。 */
function probeClass(url: string): string {
  const r = probeEntryOf(url)
  const tone = r ? probeToneOf(r) : null
  return tone ? PROBE_TONE_CLASS[tone] : 'text-muted-foreground'
}


// ---- 创建:名称 → 完整密钥展示。**同一枚明文弹层**承载两态(OSMIUM D1 归一):
// 创建态的值已在响应里(一次性),行级态的值须现取。----
const createOpen = ref(false)
const creating = ref(false)
const newName = ref('')

function openCreate(): void {
  newName.value = ''
  createOpen.value = true
}

async function submitCreate(): Promise<void> {
  const name = newName.value.trim()
  if (!name) return
  creating.value = true
  try {
    const created = await keysApi.create(name)
    // ZENITH D1:创建快照 → 名称序原位插入(零整表重取);配额 used 同步 +1
    const pageData = keysHandle.data.value
    if (pageData) {
      keysHandle.data.value = {
        ...pageData,
        keys: insertSorted(pageData.keys, created, k => k.name),
        used: pageData.used + 1,
      }
    }
    notifySuccess('common.createSuccess')
    createOpen.value = false
    keyView.value = {
      title: t('keys.createdTitle'),
      description: t('keys.revealBody'),
      value: created.key,
    }
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    creating.value = false
  }
}

// ---- 回看弹层与 `keysApi.reveal` 前端消费面随 RHODIUM_V1 D6(业主要求⑥)退役:
// 列表行已直显明文,复制钮复制所见 ⇒ 「先看一遍再复制」的中间层是纯摩擦。
// 后端 `GET /v1/keys/{id}/reveal` 保留(CLI/运维通道;业主拍板 Q2★a)。----

// ---- 三操作(RECTIFY_V1 D5):行内启停 + 硬删;受控范式失败回弹 ----
const { ask } = useConfirm()
const statusBusy = ref<number | null>(null)
const deleting = ref(false)

async function setKeyStatus(k: ApiKeyDto, active: boolean): Promise<void> {
  statusBusy.value = k.id
  try {
    // PINNACLE_V1 D6·F4:停用不前置确认(可逆操作;删除/吊销保留确认 —— 全站开关一致口径)。
    // NEXUS_V1 D1:Switch 字段以请求意图为准
    const updated = await keysApi.setStatus(k.id, active)
    await keysHandle.applySnapshot<ApiKeyDto>(
      item => item.id === k.id,
      () => mergeToggleSnapshot(updated, 'is_active', active),
    )
    notifySuccess(active ? 'keys.statusActive' : 'keys.statusDisabled')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    statusBusy.value = null
  }
}

async function deleteKey(k: ApiKeyDto): Promise<void> {
  const ok = await ask({
    title: t('keys.deleteConfirmTitle'),
    body: t('keys.deleteConfirmBody'),
    confirmText: t('common.delete'),
    cancelText: t('common.cancel'),
    destructive: true,
  })
  if (!ok) return
  deleting.value = true
  try {
    await keysApi.remove(k.id)
    // ATLAS_V1 D3:行级删除,零整表重取
    keysHandle.removeItem<ApiKeyDto>(item => item.id === k.id)
    notifySuccess('keys.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    deleting.value = false
  }
}

// ── WO-120 令④⑤:表格多选 + 行内图标动作(批量工具条维持文本风)──
const batch = useBatchSelection(() => keys.value.map(k => k.id))
const batchBusy = ref(false)

async function runBatchDelete(): Promise<void> {
  const ids = [...batch.selected.value as Set<number>]
  if (ids.length === 0) return
  const ok = await ask({
    title: t('keys.deleteConfirmTitle'),
    body: t('keys.deleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  batchBusy.value = true
  try {
    await keysApi.batchDelete(ids)
    notifySuccess('keys.deleteSuccess')
    // UNTRIHEXIUM_V1 令⑧:批删 = 逐行原位移除(零整表重取);不在当前页/筛选面
    // 的 id 无行可删(翻页后可见面由服务端真值承担,行为等值)
    const done = new Set(ids)
    for (const id of done) {
      keysHandle.removeItem<ApiKeyDto>(k => k.id === id)
    }
    batch.clear()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

// ---- 改名(RECTIFY_V3 D1:技术上可编辑的值一律可编辑) ----
const renameOpen = ref(false)
const renameBusy = ref(false)
const renameTarget = ref<ApiKeyDto | null>(null)
const renameName = ref('')

function openRename(k: ApiKeyDto): void {
  // 回显规范(D2):回填当前名称
  renameTarget.value = k
  renameName.value = k.name
  renameOpen.value = true
}

async function submitRename(): Promise<void> {
  if (!renameTarget.value) return
  const name = renameName.value.trim()
  if (!name || name === renameTarget.value.name) {
    renameOpen.value = false
    return
  }
  renameBusy.value = true
  try {
    // PINNACLE_V1 D5·V4:改名影响名称序 —— 摘除后按名重插
    const updated = await keysApi.rename(renameTarget.value.id, name)
    { const d = keysHandle.data.value
      if (d) keysHandle.data.value = { ...d, keys: replaceInSortedList(d.keys, updated, k => k.name) } }
    notifySuccess('keys.renameSuccess')
    renameOpen.value = false
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    renameBusy.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('keys.title')"
    >
      <template #actions>
        <!-- OBSIDIAN_V2 D6(要求⑧,业主点名处):配额「{used}/{limit} 枚」在卡内
             CardDescription 已呈现,页头按钮前不再重复一份 -->
        <Button
          data-testid="keys-create"
          @click="openCreate"
        >
          <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
          {{ t('keys.createKey') }}
        </Button>
      </template>
    </PageHeader>

    <!-- STRATUM_V1 D7(业主要求⑥):密钥表在上,「接入方式」卡在下(旧序倒置:
         用户来这一页的第一目的是拿密钥,不是读文档)。整卡内容见本页末尾。 -->
    <Card data-testid="keys-table">
      <CardHeader>
        <!-- OBSIDIAN_V2 D6(要求⑧):页题单源 = PageHeader;配额说明保留 -->
        <CardDescription
          v-if="keysPage"
          class="tabular-nums"
        >
          {{ quotaLabel }}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <!-- CRAFT_V1 D10: 常驻渲染 + 刷新 overlay;骨架仅首载 -->
        <div class="relative">
        <!-- WO-120 令④:批量工具条(多选管理;文本风与全站一致) -->
        <BatchToolbar
          v-if="keys.length > 0"
          :count="batch.count.value"
          :busy="batchBusy"
          @action="(kind) => { if (kind === 'delete') void runBatchDelete() }"
          @clear="batch.clear()"
        />
        <TablePanelSkeleton
          v-if="keysHandle.phase.value === 'loading'"
          bare
          :gap="0"
          :rows="keyPageSize"
          :toolbar="false"
        />
        <!-- SPECTRUM D7:错误/空双分 —— 失败态才出重试,此前错误被渲染成纯空误导 -->
        <Empty
          v-else-if="keysHandle.error.value"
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
          v-else-if="keys.length === 0"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="KeyRound" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('keys.empty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <!-- HORIZON_V1 D2:固定布局 + 档位列宽,名称列定长省略(OVR-02 业主点名) -->
        <StackTable
          v-else
        >
          <template #mobile>
            <MobileCardList :rows="keys" :empty-title="t('keys.empty')">
              <MobileCard
                v-for="k in keys"
                :key="k.id"
                :title="k.name"
                :testid="`key-mobile-${k.id}`"
                :selected="batch.isSelected(k.id)"
              >
                <template #leading>
                  <Checkbox
                    :model-value="batch.isSelected(k.id)"
                    :aria-label="k.name"
                    class="mt-0.5"
                    @update:model-value="() => batch.toggle(k.id)"
                  />
                </template>
                <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
                  <MobileCardField :label="t('keys.columnKey')" span="full" mono>
                    {{ k.key_masked }}
                  </MobileCardField>
                  <MobileCardField :label="t('keys.columnCreated')">
                    {{ formatDateTime(k.created_at) }}
                  </MobileCardField>
                  <MobileCardField :label="t('keys.columnLastUsed')">
                    {{ k.last_used_at ? formatDateTime(k.last_used_at) : t('keys.neverUsed') }}
                  </MobileCardField>
                </div>
                <template #actions>
                  <Switch
                    :model-value="k.is_active"
                    :disabled="statusBusy === k.id"
                    :aria-label="k.name"
                    @update:model-value="(v: boolean) => setKeyStatus(k, v)"
                  />
                  <RowActions :items="[
                    { key: 'view', label: t('keys.view'), icon: Eye, testId: 'keys-row-view', onSelect: () => { void openRowKey(k) } },
                    { key: 'rename', label: t('common.rename'), icon: Pencil, onSelect: () => openRename(k) },
                    { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, disabled: deleting, onSelect: () => { void deleteKey(k) } },
                  ]" />
                </template>
              </MobileCard>
            </MobileCardList>
          </template>
          <TableHeader>
            <TableRow>
              <!-- WO-120 令④:可管理表格 = 多选 -->
              <TableHead :class="COL.check.cls" data-col-display="control">
                <Checkbox
                  :model-value="batch.allSelected.value"
                  :indeterminate="batch.someSelected.value"
                  :aria-label="t('batch.selectAll')"
                  @update:model-value="() => batch.toggleAll()"
                />
              </TableHead>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('keys.columnName') }}</TableHead>
              <TableHead :class="COL.name.cls">{{ t('keys.columnKey') }}</TableHead>
              <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('keys.columnCreated') }}</TableHead>
              <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('keys.columnLastUsed') }}</TableHead>
              <TableHead :class="COL.state.cls" data-col-kind="state">{{ t('keys.columnStatus') }}</TableHead>
              <TableHead :class="COL.action.cls" />
            </TableRow>
          </TableHeader><TableBody>
            <TableRow
              v-for="k in keys"
              :key="k.id"
              v-memo="[k, batch.selected.value.has(k.id), statusBusy === k.id, deleting]"
            >
              <TableCell :class="COL.check.cls">
                <Checkbox
                  :model-value="batch.isSelected(k.id)"
                  :aria-label="k.name"
                  @update:model-value="() => batch.toggle(k.id)"
                />
              </TableCell>
              <TableCell :class="COL.name.cls">
                <TruncatedText
                  class="font-medium"
                  :text="k.name"
                />
              </TableCell>
              <TableCell :class="COL.name.cls">
                <!-- PALLADIUM_V1 D1(业主要求①):格内**恒为掩码轨**且**无「查看」动作** ——
                     明文唯一的取得路径是「复制」钮打开的按需弹层(V84/V65:明文既不进列表载荷,
                     也不驻留组件态 ⇒ 肩窥 / 截图 / 无障碍树三重外泄面结构性消失)。 -->
                <TruncatedText
                  class="min-w-0 font-mono text-xs"
                  data-testid="keys-row-value"
                  :text="k.key_masked"
                />
              </TableCell>
              <TableCell
                :class="COL.datetime.cls"
                class="text-muted-foreground"
              >
                {{ formatDateTime(k.created_at) }}
              </TableCell>
              <TableCell
                :class="COL.datetime.cls"
                class="text-muted-foreground"
              >
                {{ k.last_used_at ? formatDateTime(k.last_used_at) : t('keys.neverUsed') }}
              </TableCell>
              <TableCell :class="COL.state.cls">
                <!-- CRAFT_V1 D9: 全行内启停 Switch(含停用态;删除 destructive 文本徽章) -->
                <Switch
                  :model-value="k.is_active"
                  :disabled="statusBusy === k.id"
                  :aria-label="k.name"
                  @update:model-value="(v: boolean) => setKeyStatus(k, v)"
                />
              </TableCell>
              <TableCell :class="COL.action.cls">
                <!-- WO-120 令⑤:行内动作 = 图标菜单(RowActions);覆盖 WO-118 令② 文本风 -->
                <RowActions :items="[
                  { key: 'view', label: t('keys.view'), icon: Eye, testId: 'keys-row-view', onSelect: () => { void openRowKey(k) } },
                  { key: 'rename', label: t('common.rename'), icon: Pencil, onSelect: () => openRename(k) },
                  { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, disabled: deleting, onSelect: () => { void deleteKey(k) } },
                ]"
/>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar
          class="mt-4"
          :page="keyPage"
          :page-size="keyPageSize"
          :total="keysAll.length"
          @update:page="(p: number) => (keyPage = p)"
          @update:page-size="(s: number) => (keyPageSize = s)"
        />
        <LoadingOverlay :active="keysHandle.loadedOnce.value && keysHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- LUMEN_V1 D4(业主要求③)+ STRATUM_V1 D7(业主要求⑥「整洁」):接入方式唯一面。
         RHODIUM_V1 D7/D14:接入面 = **线路清单**(管理面 `ingress_lines` 表 +
         `/api/v1/admin/ingress-lines` + 设置卡,V40 实体不破);停用即从本清单消失。
         RUTHENIUM_V1 D2(业主要求②/V88):线路 = **管理员单源** —— 清单逐行原样吃
         `/api/v1/public/config.ingress_lines`(启用集);旧形态首行恒为客户端 origin 并自名
         「当前访问」= 运行时上下文伪装配置数据,本令根除 ⇒ 空配置 = 空态卡(Q1)。
         测速钮升**卡头 CardAction**(V80):不再坐进任何一条线路的框内,恰一枚不变;
         结果槽三态三色(V89:分档与映射单源 `lib/probe.ts`),恒定占位宽 V59 零位移。 -->
    <Card
      data-testid="keys-ingress"
    >
      <CardHeader>
        <CardTitle class="inline-flex items-center gap-2">
          <MorphIcon :icon="Network" reducedMotion="user" class="size-4 shrink-0" aria-hidden="true" />
          {{ t('keys.ingressTitle') }}
        </CardTitle>
        <CardAction>
          <Button
            variant="outline"
            size="sm"
            :aria-label="t('keys.ingressProbe')"
            data-testid="keys-probe"
            :disabled="probingAll || config.gatewayBaseUrls.length === 0"
            @click="probeAll"
          >
            <!-- THORIUM_V1 D2(令①):busy 范式 = 单枚 MorphIcon Loader2⇄Gauge 变形。 -->
            <MorphIcon
              :icon="probingAll ? Loader2 : Gauge"
              reducedMotion="user"
              class="size-4"
              :class="probingAll ? 'animate-spin' : ''"
            />
            {{ t('keys.ingressProbe') }}
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent class="flex flex-col gap-4">
        <!-- MOLYBDENUM_V1 D4(不变量 V113):空态 = **终态谓词** —— 四相位单源
             `config.configPhase`(loading/error/empty/ready 互斥),禁以快照长度
             自判(首帧/取数失败会落「假空态」;旧形态即此,A-16 销项)。 -->
        <div
          v-if="config.configPhase === 'loading'"
          class="flex flex-col gap-2"
          data-testid="keys-ingress-loading"
        >
          <Skeleton class="h-9" />
          <Skeleton class="h-9" />
        </div>
        <!-- 取数失败 = 错误态 + 重试(与空态双分,SPECTRUM D7 口径) -->
        <Empty
          v-else-if="config.configPhase === 'error'"
          class="py-6"
          data-testid="keys-ingress-error"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="RotateCw" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            <EmptyDescription>{{ t('keys.ingressLoadFailedDesc') }}</EmptyDescription>
          </EmptyHeader>
        </Empty>
        <!-- 已就位且无线路 = 中性空态,无重试(线路由管理员登记) -->
        <Empty
          v-else-if="config.gatewayBaseUrls.length === 0"
          class="py-6"
          data-testid="keys-ingress-empty"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Network" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('keys.ingressEmptyTitle') }}</EmptyTitle>
            <EmptyDescription>{{ t('keys.ingressEmptyDesc') }}</EmptyDescription>
          </EmptyHeader>
        </Empty>
        <template v-else>
          <!-- ZIRCONIUM_V1 D9(A-12 销项):行标签 = 管理员起的线名(缺省回落泛标签)
               —— 多线不再共用一个名字,来源 = /public/config.ingress_lines 行对象。
               TOPAZ_V1 D13(令⑭):**板块名单标「Base URL」一次**,行内零前缀冗余
               (行标签只在管理员起了线名时出现)。 -->
          <!-- 15D D11:区块名已由卡题「接入地址」承载,行内不再重复裸「Base URL」;
               行标签只在管理员起了线名时出现。 -->
          <CopyableValue
            v-for="(line, i) in config.gatewayLines"
            :key="line.url"
            :value="line.url"
            :label="line.name || ''"
            :test-id="`keys-line-${i}`"
            :value-test-id="`keys-line-value-${i}`"
            :copy-test-id="`keys-copy-line-${i}`"
          >
            <!-- 恒定占位槽:未测 =「—」,在途 = 空,有值 = 毫秒。宽度不随内容变 ⇒
                 测速完成不推动其它行(V59 / 业主要求⑦「禁止移位」);色随态(V89)。
                 NIOBIUM D1:窄视口让位 32px 给值轨(64↔96 走官方 `sm:` 档,非任意值),
                 两档各自恒定 ⇒ 「不位移」与「移动端可读」同时成立。 -->
            <template #trailing>
              <span
                class="w-16 shrink-0 text-right text-xs tabular-nums sm:w-24"
                :class="probeClass(line.url)"
                :data-testid="`keys-probe-slot-${i}`"
              >{{ probeText(line.url) }}</span>
            </template>
          </CopyableValue>
        </template>
      </CardContent>
    </Card>


    <!-- 创建:备注名称 -->
    <Dialog
      :open="createOpen"
      @update:open="createOpen = $event"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('keys.createKey') }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitCreate"
        >
          <div class="flex flex-col gap-2">
            <!-- SPECTRUM D6:原生 label 标签 → ui/Label -->
            <FieldLabel
              for="key-name"
              class="text-sm font-medium"
            >{{ t('keys.keyName') }}</FieldLabel>
            <Input
              id="key-name"
              v-model="newName"
              maxlength="64"
              :placeholder="t('keys.keyName')"
            />
          </div>
          <DialogFooter class="mt-4">
            <Button
              type="button"
              variant="outline"
              @click="createOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              data-testid="keys-create-submit"
              :disabled="creating || !newName.trim()"
            >
              {{ t('common.confirm') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- PALLADIUM_V1 D1:明文弹层**唯一载体**,两态共用(创建一次性 / 行级复制)。
         关闭即 `closeKeyView()` 摘除值 ⇒ 明文不驻留组件态(V84)。 -->
    <KeyPlaintextDialog
      :open="keyView !== null"
      :title="keyView?.title ?? ''"
      :description="keyView?.description ?? ''"
      :value="keyView?.value ?? null"
      :loading="keyViewBusy"
      @update:open="(v: boolean) => { if (!v) closeKeyView() }"
    />

    <!-- 改名(RECTIFY_V3 D1) -->
    <Dialog
      :open="renameOpen"
      @update:open="renameOpen = $event"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('keys.renameTitle') }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitRename"
        >
          <FieldLabel for="key-rename">{{ t('keys.keyName') }}</FieldLabel>
          <Input
            id="key-rename"
            v-model="renameName"
            maxlength="64"
          />
          <DialogFooter class="mt-4">
            <Button
              type="button"
              variant="outline"
              :disabled="renameBusy"
              @click="renameOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="renameBusy || !renameName.trim()"
            >
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- 回看弹层整块随 RHODIUM_V1 D6(业主要求⑥)退役:明文已在行内,
         「先看一遍再复制」的中间层只剩摩擦(STRATUM D6 口径被本后令否决)。 -->
  </div>
</template>
