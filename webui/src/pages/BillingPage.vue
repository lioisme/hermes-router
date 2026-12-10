<script setup lang="ts">
import { amountModeOf, directionKeyOf } from '@/lib/direction'
/**
* 账单页(PORTAL_V2 §5.3.3,D4):替代旧"调用日志"页。
 * 列:ID / 密钥名称 / 消费模型 / 消费金额(USD) / 输入 / 输出 / 缓存命中 /
 *     消费时间(本地时区) / 消费状态;时间档位 + 自定义区间、模型筛选、服务端分页。
 * 数据源:GET /v1/usage/logs(密钥归因与缓存命中为 PORTAL_V2 新口径)。
 * AURUM_V1(R11):金额展示单源 formatUsd(美分轨道已退役)。
 * SPECTRUM_V1 D3:钱包摘要卡退役(业主要求③)—— 余额/兑换/流水唯一入口 = 专属钱包页。
 * SPECTRUM_V1 D7:列表空态错误/空双分 —— 「重试」仅在失败态出现(要求⑦)。
 * SPECTRUM_V1 D6:自定义区间 <Input type=date> 双件 → DateRangePicker(要求⑥)。
 * **ZINC_V1 D2(第八十一次业主令②;ADR-ZN-02)**:「方向」列与文本徽标退役
 * (FERRUM_V1 D8 的第十一列) ⇒ 十列闭集;方向由行首 已退役的方向件 承载
 * (形状 + 色彩 + aria 三通道;零新增列)。
 * **RADIUM_V1 D1(第八十七次业主令①)**:两向 KPI 板块(消费支出/生产收入)退役 ——
 * 账单页只留表格(筛选 + 台账 + 分页);金额方向语义由行内 `AmountPair` 承载。
 * **SEABORGIUM_V1 D8(第一百零三次业主令⑧)**:DUBNIUM D1 曾把「累计生产/消费」
 * 两向 KPI 承接回账单页头;本令改判**移除两卡、账单页仅留表格列表**(方向筛选保留为表列控件)。
 */
import type { AcceptableValue } from '@/components/ui/select'
import { computed, ref, watch } from 'vue'
import { notifyError } from '@/lib/notify'
import { gatewayApi } from '@/api'
import type { CallLogDto, CallMatchesDto, UsageDirection } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { defaultRangeYmd, formatDateTime, formatLatency, EMPTY_VALUE } from '@/lib/format'
import { TOKEN_SERIES } from '@/lib/domain/trend'
import { RANGE_ORDER, calendarRangeYmd, isRollingRange, rollingWindowEpoch, type RangeKey } from '@/lib/ranges'
import { usageFilters } from '@/lib/domain/usage'
import { formatNumber, formatUsd } from '@/lib/money'
import { callStatusBadge, settlementStatusBadge } from '@/lib/status'
import { DETAIL_GROUP_LABEL } from '@/lib/domain/metrics'
import { DateRangePicker } from '@/lib/components'
import { ModelCallsCard } from '@/lib/components'
import { RangeToggle } from '@/lib/components'
import { CopyButton } from '@/lib/components'
import { KvGroup } from '@/lib/components'
import { KvRow } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { PagerBar, FilterBar } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { ModelIcon } from '@/lib/components'
import { AmountPair } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import {
  Card,
  CardContent,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { useUiStore } from '@/stores/ui'

const ui = useUiStore()
/** 时间档定义与词面单源 `lib/ranges.ts`(SILICON_V1 D4/D10.4) */
const RANGE_OPTIONS = RANGE_ORDER.billing

const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const range = ref<RangeKey>('7d')
// CREST_V1 D9(业主要求⑨,取代 AURUM D12「今天..今天」):自定义档输入框
// 初始即预填「今天向前共一周」(today-6..today,与 7d 档同源)。
const customFrom = ref(defaultRangeYmd().from)
const customTo = ref(defaultRangeYmd().to)
// 兜底:切入 custom 档且两框皆空时再预填(RECTIFY_V2 D7 语义保留)
watch(range, (v) => {
  if (v === 'custom' && !customFrom.value && !customTo.value) {
    const def = defaultRangeYmd()
    customFrom.value = def.from
    customTo.value = def.to
  }
})
const modelFilter = ref('')
/** FERRUM_V1 D8:三值方向筛选(全部/消费模型/生产模型;缺省全部). */
const direction = ref<UsageDirection>('all')
const detail = ref<CallLogDto | null>(null)

const resolvedWindow = computed<{ dateFrom?: string, dateTo?: string, fromEpoch?: number, toEpoch?: number } | null>(() => {
  if (range.value === 'custom') {
    return customFrom.value && customTo.value ? { dateFrom: customFrom.value, dateTo: customTo.value } : null
  }
  // SILICON_V1 D4:「近 24 小时」= 滚动窗(epoch 入参);其余档 = 本地日历日。
  if (isRollingRange(range.value)) {
    const { from, to } = rollingWindowEpoch()
    return { fromEpoch: from, toEpoch: to }
  }
  const ymd = calendarRangeYmd(range.value)
  return ymd ? { dateFrom: ymd[0], dateTo: ymd[1] } : null
})

// 可选模型 = **目录面全量活跃平台模型**（ZINC_V1 D4；第八十一次业主令⑤；审计 ZN-17）。
//
// 旧形态吃 `/api/v1/v1/models`（= 可服务集 ≡ 有可路由腿的模型）⇒ 平台已登记但**零腿**
// 的模型在筛选器里消失，用户账单里明明有它的历史行却筛不出来（令⑤ 的「筛选器
// 不显示模型」两个根因之一）。目录面 = `is_active` 全量 ⇒ 零腿模型可筛。
//
// 为什么不复用 `/api/v1/catalog/models` 之外再拉一次 `/api/v1/v1/models`：两面的集合关系
// 是「目录面 ⊇ 方言面」（ADR-ZN-03），筛选器要的是**更大**的那一面。
const modelsHandle = useAsyncData(signal => gatewayApi.catalogModels({ signal }))

// TERBIUM_V1 D1(令③):个人账单只标注 Key(用户面 `/api/v1/usage/logs` 白名单不含
// `username`,本人语义由 Key 承载)⇒ 会话 displayName 引用整链退役。

const logsHandle = useAsyncData(async (signal) => {
  const w = resolvedWindow.value
  if (!w) return { items: [], total: 0, page: page.value, pageSize: pageSize.value }
  // APOGEE_V1 D2.5:参集单源(含 tz —— 账单页此前零 tz,日界退化为 UTC)
  return gatewayApi.usageLogs(
    {
      ...usageFilters({ model: modelFilter.value, ...w }),
      direction: direction.value,
      page: page.value,
      page_size: pageSize.value,
    },
    signal,
  )
}, { arrayKey: 'items', refetchInterval: 2000 })

// SEABORGIUM_V1 D8:两向 KPI(消费/生产)已随令⑧移除,账单页仅留表格列表;
// 方向筛选(全部/消费/生产)保留为表列控件,只影响明细行取数。
const rows = computed(() => logsHandle.data.value?.items ?? [])
const total = computed(() => logsHandle.data.value?.total ?? 0)

// MOSCOVIUM_V1 D5(令①):撮合轨迹(详情抽屉懒取;零尝试 = 请求未出站,不展示)
const matchTrail = ref<CallMatchesDto | null>(null)
async function openDetail(log: CallLogDto): Promise<void> {
  detail.value = log
  matchTrail.value = null
  try {
    matchTrail.value = await gatewayApi.usageMatches(log.request_id)
  } catch {
    // 轨迹缺行(越权/滚出)= 静默不展示;详情主体不受影响
  }
}

// 区间/筛选变化回到第 1 页并重取(方向筛选只影响明细)
watch([range, customFrom, customTo, modelFilter, direction], () => {
  page.value = 1
  void logsHandle.run()
})

// ZENITH D2:只读加载失败 → toast;页面呈现中性空态 + 重试(错误细节不上页面)
watch(() => logsHandle.error.value, (err) => {
  if (err) notifyError(err)
})

function statusOf(log: CallLogDto) {
  return callStatusBadge(log.status)
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('billing.title')"
    />

    <Card>
      <!-- UNHEXBIUM W1(令①):页级筛选行唯一容器 = FilterBar(旧形态住 CardHeader 裸 flex 层) -->
      <CardContent class="flex flex-col gap-4 pt-6">
        <FilterBar>
          <!-- 时间档 = `RangeToggle` 单源(SILICON_V1 D10.4) -->
          <RangeToggle
            v-model="range"
            :ranges="RANGE_OPTIONS"
            test-id-prefix="billing-range"
          />
          <!-- SPECTRUM D6:区间单组件(AURORA D6 口径;非自定义档置灰常驻) -->
          <DateRangePicker
            :from="customFrom || null"
            :to="customTo || null"
            :placeholder="t('common.dateRangePlaceholder')"
            :disabled="range !== 'custom'"
            @update:from="(v) => (customFrom = v ?? '')"
            @update:to="(v) => (customTo = v ?? '')"
          />
          <!-- MENDELEVIUM_V1 D4(令⑦):筛选项源 = modelsHandle;未就绪前禁用
               (同卡两源分时就绪,禁「空筛选项可点」)。 -->
          <Select
            :model-value="modelFilter === '' ? 'all' : modelFilter"
            :disabled="!modelsHandle.loadedOnce.value"
            @update:model-value="(v: AcceptableValue) => (modelFilter = v === 'all' ? '' : String(v))"
          >
            <SelectTrigger
              class="w-full sm:w-44"
              data-testid="billing-model-filter"
              :aria-label="t('billing.columnModel')"
            >
              <!-- RECTIFY_V2 D6:"全部"为显式选中值,不用 placeholder 表达 -->
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                value="all"
                class="text-xs"
              >
                {{ t('common.all') }}
              </SelectItem>
              <SelectItem
                v-for="m in modelsHandle.data.value?.data ?? []"
                :key="m.id"
                :value="m.name"
                class="font-mono text-xs"
              >
                <ModelIcon :name="m.name" size="size-3.5" />
                {{ m.name }}
              </SelectItem>
            </SelectContent>
          </Select>
          <!-- FERRUM_V1 D8:方向筛选(全部/消费模型/生产模型) -->
          <Select
            :model-value="direction"
            @update:model-value="(v: AcceptableValue) => (direction = String(v) as UsageDirection)"
          >
            <SelectTrigger
              class="w-full sm:w-36"
              data-testid="billing-direction-filter"
              :aria-label="t('billing.filterDirection')"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all" class="text-xs">
                {{ t('billing.directionAll') }}
              </SelectItem>
              <SelectItem value="consumed" class="text-xs">
                {{ t('billing.directionConsumed') }}
              </SelectItem>
              <SelectItem value="produced" class="text-xs">
                {{ t('billing.directionProduced') }}
              </SelectItem>
              <SelectItem value="called" class="text-xs">
                {{ t('billing.directionCalled') }}
              </SelectItem>
            </SelectContent>
          </Select>
        </FilterBar>
        <!-- CRAFT_V1 D10:内容常驻,刷新 overlay;骨架仅首载 -->
        <div class="relative">
          <!-- THORIUM D7(令⑦/R-4):调用日志表体上收 `ModelCallsCard`(唯一实现;
               指标列 = Key 单行;行点击详情保留在宿主)。骨架/错误/空态在组件内分形。 -->
          <ModelCallsCard
            :logs="rows"
            :loading="logsHandle.loading.value"
            :loaded-once="logsHandle.loadedOnce.value"
            :error="Boolean(logsHandle.error.value)"
            @row-click="openDetail"
          />
          <PagerBar
            class="mt-4"
            :page="page"
            :page-size="pageSize"
            :total="total"
            @update:page="(p: number) => { page = p; void logsHandle.run() }"
            @update:page-size="(s: number) => { pageSize = s; page = 1; void logsHandle.run() }"
          />
        </div>
      </CardContent>
    </Card>

    <!-- 行详情 -->
    <Dialog
      :open="detail !== null"
      @update:open="(v: boolean) => { if (!v) detail = null }"
    >
      <DialogContent :class="DIALOG_WIDTH.lg">
        <DialogHeader>
          <!-- STRATUM D3:标题不再显内部自增行号(`#id` = 机制面,Q4 拍板删除) -->
          <DialogTitle>{{ t('logs.detailTitle') }}</DialogTitle>
        </DialogHeader>
        <!-- STRATUM_V1 D3(业主要求③,否决 OBSIDIAN_V2 D6 的「只留增量」口径):
             账单行的详情弹窗 = 该行**对用户有意义的全集**(时间/密钥/模型/Token 四值/
             延迟/首 Token/费用/状态/客户端 IP/Request ID/失败原因)。
             上游归因与内部编号不在用户面(机制旁白禁令 + /v1 出参已白名单投影)。
             取值轨全部复用:`TOKEN_SERIES`(名 + 取值器)、formatNumber/formatUsd/
             formatLatency、callStatusBadge ⇒ 框内零第二份格式化(V21)。 -->
        <div
          v-if="detail"
          class="flex flex-col gap-2 text-sm"
        >
          <!-- GERMANIUM_V1 D3(V158,业主令①):与全局用量台账同组同序 ——
               组序唯一声明位 = `lib/metrics.ts::DETAIL_GROUP_ORDER`。 -->
          <KvGroup :label="t(DETAIL_GROUP_LABEL.identity)" />
          <KvRow :label="t('billing.columnTime')">
            <span class="tabular-nums">{{ formatDateTime(detail.created_at) }}</span>
          </KvRow>
          <KvRow :label="t('billing.columnKeyName')">
            <TruncatedText :text="detail.api_key_name || EMPTY_VALUE" />
          </KvRow>
          <!-- ZINC_V1 D2(令②):详情弹层的「方向」文本行退役 —— 指示器并入模型身份行
               (同一件、同一语义;不再有「方向」这个指标名 / 文本徽标)。 -->
          <KvRow :label="t('billing.columnModel')">
            <span class="inline-flex min-w-0 items-center gap-1.5">
              <ModelIcon
                :name="detail.virtual_model_name"
                :model-vendor-key="detail.model_vendor"
                size="size-3.5"
              />
              <TruncatedText :text="detail.virtual_model_name ?? EMPTY_VALUE" />
            </span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.metering)" />
          <KvRow
            v-for="s in TOKEN_SERIES"
            :key="s.key"
            :label="t(s.label)"
          >
            <span class="tabular-nums">{{ formatNumber(s.value(detail)) }}</span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.timing)" />
          <KvRow :label="t('metrics.latency')">
            <span class="tabular-nums">{{ formatLatency(detail.latency_ms) }}</span>
          </KvRow>
          <KvRow :label="t('billing.columnTtft')">
            <span class="tabular-nums">{{ formatLatency(detail.ttft_ms) }}</span>
          </KvRow>
          <KvRow :label="t('metrics.duration')">
            <span class="tabular-nums">{{ formatLatency(detail.duration_ms) }}</span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.cost)" />
          <!-- BERKELIUM D3(令②):弹层语境 = kv 档(V28/V33 键左值右;cell 档只属表格格内) -->
          <AmountPair
            layout="kv"
            :mode="amountModeOf(detail)"
            :primary="detail.list"
            :secondary="detail.record_type === 'production' ? (detail.received ?? null) : (detail.paid ?? null)"
          />
          <!-- FLEROVIUM D4/D6(令④⑥):类型 / 倍率 / 对手方 / 结算状态 -->
          <KvRow :label="t('billing.recordType')">
            <Badge variant="outline" data-testid="detail-record-type">{{ t(directionKeyOf(detail)) }}</Badge>
          </KvRow>
          <KvRow :label="t('billing.multiplier')">
            <span class="tabular-nums">{{ detail.multiplier }}×</span>
          </KvRow>
          <KvRow :label="t('billing.counterparty')">
            <span>{{ t('billing.counterpartyPlatform') }}</span>
          </KvRow>
          <KvRow :label="t('billing.settlementStatus')">
            <Badge :variant="settlementStatusBadge(detail.settlement_status).variant" :class="settlementStatusBadge(detail.settlement_status).class" data-testid="detail-settlement-status">{{ settlementStatusBadge(detail.settlement_status).label }}</Badge>
          </KvRow>
          <!-- LAWRENCIUM_V1 D6(令⑪)+ FLEROVIUM D5:欠额来自应收切片 -->
          <KvRow v-if="(detail.unbilled ?? 0) > 0" :label="t('billing.unbilled')">
            <span class="tabular-nums text-warning-foreground">{{ formatUsd(detail.unbilled) }}</span>
          </KvRow>
          <!-- MOSCOVIUM_V1 D5(令①):撮合轨迹(重匹配证据;失败尝试零资金) -->
          <template v-if="matchTrail && matchTrail.attempts.length > 0">
            <KvGroup :label="t('billing.matchTrail')" />
            <KvRow
              v-for="a in matchTrail.attempts"
              :key="a.attempt_no"
              :label="t('billing.matchAttempt', { n: a.attempt_no })"
              :data-testid="`detail-match-attempt-${a.attempt_no}`"
            >
              <span class="tabular-nums">
                <!-- MOSCOVIUM_V1 D4(GA-02):用户面零归因列 —— 成败 + 耗时(码面归管理端) -->
                {{ a.outcome === 'matched' ? t('metrics.callStatus.ok') : t('metrics.callStatus.failed') }}
                <template v-if="a.elapsed_ms != null"> · {{ formatLatency(a.elapsed_ms) }}</template>
              </span>
            </KvRow>
          </template>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.quality)" />
          <KvRow :label="t('metrics.status')">
            <Badge
              :variant="statusOf(detail).variant"
              :class="statusOf(detail).class"
            >
              {{ statusOf(detail).label }}
            </Badge>
          </KvRow>
          <KvRow
            v-if="detail.error_message"
            :label="t('billing.errorTitle')"
          >
            <TruncatedText
              class="break-all text-destructive"
              :text="detail.error_message"
            />
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.context)" />
          <KvRow :label="t('billing.columnClientIp')">
            <TruncatedText
              class="font-mono text-xs"
              :text="detail.client_ip || EMPTY_VALUE"
            />
          </KvRow>
          <!-- GERMANIUM_V1 D1(V156):「用什么发的」与「上游那次的单号」──
               用户要报障时唯一能自己粘出去的两件凭据 ⇒ 复制必经 CopyButton(V118)。 -->
          <KvRow :label="t('metrics.userAgent')">
            <TruncatedText
              class="font-mono text-xs"
              :text="detail.user_agent || EMPTY_VALUE"
            />
          </KvRow>
          <KvRow :label="t('logs.detailRequestId')">
            <span class="flex min-w-0 items-center justify-end gap-1">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.request_id"
              />
              <CopyButton
                :text="detail.request_id"
                size="icon-xs"
                variant="ghost"
                :label-key="t('logs.copyRequestId')"
                test-id="copy-request-id"
              />
            </span>
          </KvRow>
          <!-- 批3R(Q7):端点指标双行 —— 入站 = 平台协议路径,出站 = 上游路径真值
               (base_url 语义退役,商业机密)。 -->
          <KvRow :label="t('metrics.inbound')">
            <span class="min-w-0">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.request_path || EMPTY_VALUE"
              />
            </span>
          </KvRow>
          <KvRow :label="t('metrics.outbound')">
            <span class="min-w-0">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.upstream_endpoint || EMPTY_VALUE"
              />
            </span>
          </KvRow>
          <KvRow :label="t('metrics.stream')">
            <span class="text-xs tabular-nums">{{
              detail.stream == null
                ? EMPTY_VALUE
                : detail.stream
                  ? t('metrics.streamOn')
                  : t('metrics.streamOff')
            }}</span>
          </KvRow>
          <KvRow :label="t('metrics.reasoningEffort')">
            <span class="text-xs tabular-nums">{{ detail.reasoning_effort ?? EMPTY_VALUE }}</span>
          </KvRow>
        </div>
      </DialogContent>
    </Dialog>
  </div>
</template>
