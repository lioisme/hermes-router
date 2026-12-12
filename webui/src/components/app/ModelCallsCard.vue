<script setup lang="ts">
import { amountModeOf, directionKeyOf } from '@/lib/direction'
/**
 * 模型调用列表卡(THORIUM_V1 D7;第八十九次业主令⑦/R-4)= **唯一实现**。
 *
 * 列契约(与 HOLMIUM D7 十列闭集同轨,`docs/DESIGN.md` V-P8 族):
 *   模型(sticky)→ 推理力度 → 请求路径 → 客户端 IP → 计价模式 → Token → 费用
 *   → 时延 → **指标列** → 时间。
 *
 * **指标列统一**(第一百一十九次业主令⑧:「账单界面的模型调用记录表格完全和全局
 * 用量界面一样……除全局用量不需要掩码脱敏与上游原始状态信息外,其它一模一样」):
 * 两页同列同序同细节 —— 「用户」列 = `UserKeyCell`(用户名上 / Key 名下)。旧
 * `metric="key"` 单行分叉退役;差异只剩**服务端投影**(脱敏与上游归因可见性)。
 *
 * 数据面:两宿主(账单页 / 管理台全局用量)统一吃 `CallLogDto[]`;行交互
 * (`row-click` 详情)由宿主承载 —— 组件零业务语义(组件不猜业务)。
 *
 * **BARIUM_V1 D4/D5(第一百零九次业主令 TG09)**:①「状态」徽标列插入模型与
 * Key 之间(十一列闭集,TERMS §25;徽标 = 码+五语文案,单源 `httpStatusBadge`);
 * ②失败行整行红底退役(本令反例:视觉替代语义;状态表达归徽标,成功/失败行
 * 统一零装饰,sr-only 语义保留)。
 *
 * **UNTRITRIUM 批3 C4(第一百三十一次业主令④)**:「端点」(入站)后插入「出站端点」列
 * (业主裁决 Q3 管理+用户双面显示)。
 *
 * **UNTRITRIUM 批3R(追加令②/Q7 改判)**:「端点 + 出站端点」两列合并为**单列「端点」
 * 双行**(入站 = 平台协议路径 / 出站 = 上游路径真值 `upstream_path`,写侧尝试开站
 * 落库);base_url 语义退役 —— API Base URL 属商业机密。十一列闭集。
 */
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import type { CallLogDto } from '@/api'
import { computed } from 'vue'
import { formatDateTime } from '@/lib/format'
import { EMPTY_VALUE } from '@/lib/format'
import { COL } from '@/lib/columns'
import { httpStatusBadge, inflightDotClass } from '@/lib/status'
import { Badge } from '@/components/ui/badge'
import { t, type MessageKey } from '@/locales'
import {
  AmountPair,
  AppTooltip,
  LatencyCell,
  LoadingOverlay,
  MobileCard,
  MobileCardField,
  MobileCardList,
  ModelIcon,
  TokenUsageCell,
  TruncatedText,
  UserKeyCell,
} from '@/lib/components'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import {
  StackTable,
} from '@/lib/components'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'

const props = withDefaults(defineProps<{
  logs: CallLogDto[]
  loading?: boolean
  loadedOnce?: boolean
  error?: boolean
  /** 行首 sticky(稠密台账契约;窄容器由调用方决定) */
  stickyModel?: boolean
  /** 空态词面键(管理面保留 adminUsage.empty 词面;缺省 = 用户面 logs.empty) */
  emptyKey?: MessageKey
}>(), {
  loading: false,
  loadedOnce: false,
  error: false,
  stickyModel: true,
  emptyKey: 'logs.empty',
})

const emit = defineEmits<{ 'row-click': [log: CallLogDto] }>()

/** HOLMIUM D7:模型列 = 行首 sticky 列(th/td 同串) */
const MODEL_STICKY_CLS = 'sticky left-0 z-10 bg-card'

/** 计费模式列显词(15D D05 列契约:per_request=按次;其余=按量;缺失=—)。
 *  THORIUM D7:随调用列表唯一实现上收(账单/管理两页旧副本随抽取自灭)。 */
function billingModeLabel(mode?: string | null) {
  if (!mode) return EMPTY_VALUE
  return mode === 'per_request' ? t('metrics.perRequest') : t('metrics.perToken')
}

/** 令⑤:对业主/用户呈现的四态闭集(内部六态仅作诊断事实,禁直出路由过程)。
 *  matching → 请求中(解析与选路是网关内部阶段)、settling → 响应中(上游已答,
 *  正在结算);内部态仍可从管理端轨迹看。 */
type PublicInflightPhase = 'queued' | 'requesting' | 'responding' | 'completed'

function publicPhase(state: CallLogDto['phase']): PublicInflightPhase {
  switch (state) {
    case 'queued': return 'queued'
    case 'responding':
    case 'settling':
      return 'responding'
    case 'completed':
      return 'completed'
    default:
      return 'requesting'
  }
}

function inflightStateLabel(state: CallLogDto['phase']): string {
  return t(`metrics.inflight.${publicPhase(state)}` as MessageKey)
}

const rows = computed(() => props.logs.map(log => ({ key: `l:${log.id}`, log })))

</script>

<template>
  <div class="relative">
    <div
      v-if="error"
      class="py-10"
    >
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
    </div>
    <!-- URANIUM D10(令⑪):首载相骨架(旧形态:loadedOnce=false 时表体全白) -->
    <div
      v-else-if="props.loading && !props.loadedOnce"
      class="flex flex-col gap-2 py-4"
      data-slot="model-calls-first-load"
    >
      <Skeleton
        v-for="i in 6"
        :key="i"
        class="h-10"
      />
    </div>
    <Empty
      v-else-if="!loading && props.logs.length === 0"
      class="py-10"
    >
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="Inbox" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t(props.emptyKey) }}</EmptyTitle>
      </EmptyHeader>
    </Empty>
    <template v-else>
      <StackTable
        wide-scroll
      >
      <template #mobile>
        <MobileCardList :rows="rows" :loading="props.loading && !props.loadedOnce" :empty-title="t(props.emptyKey)">
          <MobileCard
            v-for="row in rows"
            :key="row.key"
            :title="row.log.virtual_model_name ?? EMPTY_VALUE"
            :testid="`model-call-mobile-${row.log.id}`"
            @click="emit('row-click', row.log)"
          >
            <template #leading>
              <ModelIcon class="mt-0.5 shrink-0" :name="row.log.virtual_model_name" :model-vendor-key="row.log.model_vendor" :label="row.log.virtual_model_name ?? undefined" size="size-4" />
            </template>
            <template #badge>
              <div class="flex flex-col items-end gap-1">
                <Badge
                  :variant="(row.log.phase && row.log.phase !== 'completed') ? 'secondary' : httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).variant"
                  :class="(row.log.phase && row.log.phase !== 'completed') ? '' : httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).class"
                  class="tabular-nums"
                  data-testid="call-status-badge"
                >
                  <span v-if="(row.log.phase && row.log.phase !== 'completed')" class="flex items-center gap-1.5"><span class="inline-block" :class="inflightDotClass(publicPhase(row.log.phase))" aria-hidden="true" />{{ inflightStateLabel(row.log.phase) }}</span><span v-else>{{ httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).label }}</span>
                </Badge>
                <Badge variant="outline" class="text-2xs">{{ t(directionKeyOf(row.log)) }}</Badge>
              </div>
            </template>
            <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
              <MobileCardField :label="t('metrics.cost')">
                <span v-if="(row.log.phase && row.log.phase !== 'completed')">{{ EMPTY_VALUE }}</span>
                <AmountPair v-else :mode="amountModeOf(row.log)" :primary="row.log.list" :secondary="row.log.record_type === 'production' ? (row.log.received ?? null) : (row.log.paid ?? null)" />
              </MobileCardField>
              <MobileCardField :label="t('metrics.tokens')">
                <span v-if="(row.log.phase && row.log.phase !== 'completed')">{{ EMPTY_VALUE }}</span>
                <TokenUsageCell v-else :total="row.log.total_tokens" :prompt="row.log.prompt_tokens" :completion="row.log.completion_tokens" :cached="row.log.cached_tokens" />
              </MobileCardField>
              <MobileCardField :label="t('metrics.latency')">
                <LatencyCell :latency="row.log.latency_ms" :ttft="row.log.ttft_ms" :duration="row.log.duration_ms" />
              </MobileCardField>
              <MobileCardField :label="t('metrics.time')">
                {{ formatDateTime(row.log.started_at ?? row.log.created_at) }}
              </MobileCardField>
              <MobileCardField :label="t('adminUsage.columnUser')">
                <UserKeyCell :username="row.log.username ?? null" :key-name="row.log.api_key_name" />
              </MobileCardField>
              <MobileCardField :label="t('metrics.billingMode')">
                {{ billingModeLabel(row.log.billing_mode) }}
              </MobileCardField>
              <MobileCardField :label="t('metrics.endpoint')" span="full" mono>
                {{ row.log.request_path || EMPTY_VALUE }} → {{ row.log.upstream_endpoint || EMPTY_VALUE }}
              </MobileCardField>
              <MobileCardField :label="t('metrics.clientIp')" mono>
                <TruncatedText :text="row.log.client_ip || EMPTY_VALUE" />
              </MobileCardField>
              <MobileCardField :label="t('metrics.reasoningEffort')">
                {{ row.log.reasoning_effort ?? EMPTY_VALUE }}
              </MobileCardField>
            </div>
          </MobileCard>
        </MobileCardList>
      </template>
      <TableHeader>
        <TableRow>
          <!-- DUBNIUM_V1 D6(令⑥):列序 = 模型 / 用户(或Key) / 计价模式 / Token /
               费用 / 延迟 / 推理强度 / 端点(双行) / IP / 时间。
               BARIUM_V1 D4(TG09):模型与用户(或Key)之间插入「状态」徽标列;
               UNTRITRIUM 批3R(Q7 改判):「端点」单列双行 = 入站/出站路径,替代
               批3 C4 的「端点+出站端点」两列(十一列闭集;base_url 不出)。 -->
          <TableHead :class="[COL.model.cls, props.stickyModel ? MODEL_STICKY_CLS : '']" data-col-display="identity">{{ t('billing.columnModel') }}</TableHead>
          <TableHead :class="[COL.badge.cls]" data-testid="col-call-status">{{ t('metrics.status') }}</TableHead>
          <TableHead :class="[COL.ref.cls]">{{ t('adminUsage.columnUser') }}</TableHead>
          <TableHead :class="[COL.label.cls]" data-col-priority="secondary">{{ t('metrics.billingMode') }}</TableHead>
          <TableHead :class="[COL.metric.cls]">{{ t('metrics.tokens') }}</TableHead>
          <TableHead :class="[COL.metric.cls]">{{ t('metrics.cost') }}</TableHead>
          <TableHead :class="[COL.metric.cls]">{{ t('metrics.latency') }}</TableHead>
          <TableHead :class="[COL.label.cls]" data-col-priority="secondary">{{ t('metrics.reasoningEffort') }}</TableHead>
          <TableHead :class="[COL.endpoint.cls]" data-col-display="mono">{{ t('metrics.endpoint') }}</TableHead>
          <TableHead :class="[COL.ip.cls]" data-col-display="mono" data-col-priority="secondary">{{ t('metrics.clientIp') }}</TableHead>
          <TableHead :class="[COL.datetime.cls]">{{ t('metrics.time') }}</TableHead>
        </TableRow>
      </TableHeader><TableBody>
        <!-- 令④:进行时与终态**同轴混排**(受理时间降序),不按状态置顶。
             令⑤:进行时徽标 = 四态词面 + 呼吸点 + Tooltip(状态说明/已耗时/尝试数)。
             令③⑧:进行时也出「用户/Key」与记录类型(与终态同一单元格、同一列序)。 -->
        <!-- UNTRIHEXIUM_V1 令⑦:行级 v-memo(行对象恒等 ⇒ 非本行变更零重渲染;
             refetch 换新数组仍按新对象重渲 —— 渲染压力主修 = 轮询降频) -->
        <TableRow
          v-for="row in rows"
          :key="row.key"
          v-memo="[row]"
          class="cursor-pointer"
            data-testid="model-call-row"
            :data-record-type="row.log.record_type"
            :data-direction="row.log.direction"
            :data-status="row.log.status"
            @click="emit('row-click', row.log)"
          >
            <TableCell :class="[COL.model.cls, props.stickyModel ? MODEL_STICKY_CLS : '']">
              <span class="flex items-center gap-1.5">
                <span class="sr-only">{{ (row.log.phase && row.log.phase !== 'completed') ? inflightStateLabel(row.log.phase) : (row.log.status === 'error' ? t('status.error') : t('status.success')) }}</span>
                <ModelIcon
                  class="shrink-0"
                  :name="row.log.virtual_model_name"
                  :model-vendor-key="row.log.model_vendor"
                  :label="row.log.virtual_model_name ?? undefined"
                  size="size-4"
                />
                <TruncatedText class="min-w-0 font-medium" :text="row.log.virtual_model_name ?? EMPTY_VALUE" />
              </span>
            </TableCell>
            <TableCell :class="[COL.badge.cls]" data-testid="cell-call-status">
              <div class="flex flex-col items-start gap-1">
                <AppTooltip>
                  <Badge
                    :variant="(row.log.phase && row.log.phase !== 'completed') ? 'secondary' : httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).variant"
                    :class="(row.log.phase && row.log.phase !== 'completed') ? '' : httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).class"
                    class="tabular-nums"
                    data-testid="call-status-badge"
                  >
                    <span v-if="(row.log.phase && row.log.phase !== 'completed')" class="flex items-center gap-1.5"><span class="inline-block" :class="inflightDotClass(publicPhase(row.log.phase))" aria-hidden="true" />{{ inflightStateLabel(row.log.phase) }}</span><span v-else>{{ httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).label }}</span>
                  </Badge>
                  <template #content>
                    <div class="flex flex-col gap-1 text-xs">
                      <span class="font-medium">{{ (row.log.phase && row.log.phase !== 'completed') ? inflightStateLabel(row.log.phase) : httpStatusBadge(row.log.http_status, row.log.status, row.log.error_code).label }}</span>
                      <span v-if="(row.log.phase && row.log.phase !== 'completed')">{{ t('metrics.inflight.elapsed', { ms: row.log.duration_ms ?? EMPTY_VALUE }) }}</span><span v-else>{{ row.log.status === 'error' ? t('metrics.inflight.failedLabel') : t('metrics.inflight.okLabel') }}</span>
                    </div>
                  </template>
                </AppTooltip>
                <Badge
                  variant="outline"
                  class="max-w-full text-2xs"
                  data-testid="call-record-type"
                >
                  {{ t(directionKeyOf(row.log)) }}
                </Badge>
              </div>
            </TableCell>
            <TableCell :class="[COL.ref.cls]">
              <UserKeyCell
                :username="row.log.username ?? null"
                :key-name="row.log.api_key_name"
              />
            </TableCell>
            <TableCell :class="[COL.label.cls]">
              <TruncatedText class="text-xs" :text="billingModeLabel(row.log.billing_mode)" />
            </TableCell>
            <TableCell :class="[COL.metric.cls]">
              <span v-if="(row.log.phase && row.log.phase !== 'completed')">{{ EMPTY_VALUE }}</span>
              <TokenUsageCell
                v-else
                :total="row.log.total_tokens"
                :prompt="row.log.prompt_tokens"
                :completion="row.log.completion_tokens"
                :cached="row.log.cached_tokens"
              />
            </TableCell>
            <TableCell :class="[COL.metric.cls]">
              <span v-if="(row.log.phase && row.log.phase !== 'completed')">{{ EMPTY_VALUE }}</span>
              <AmountPair
                v-else
                :mode="amountModeOf(row.log)"
                :primary="row.log.list"
                :secondary="row.log.record_type === 'production' ? (row.log.received ?? null) : (row.log.paid ?? null)"
              />
            </TableCell>
            <TableCell :class="[COL.metric.cls, 'text-muted-foreground']">
              <LatencyCell
                :latency="row.log.latency_ms"
                :ttft="row.log.ttft_ms"
                :duration="row.log.duration_ms"
              />
            </TableCell>
            <TableCell :class="[COL.label.cls]">
              <TruncatedText class="text-xs tabular-nums" :text="row.log.reasoning_effort ?? EMPTY_VALUE" />
            </TableCell>
            <TableCell :class="[COL.endpoint.cls]">
              <!-- 批3R(Q7):单列双行 —— 上行入站(平台协议路径),下行出站(上游
                   路径真值;None = 未出站/存量行,诚实缺位占位)。 -->
              <div class="flex min-w-0 flex-col gap-0.5">
                <span class="flex min-w-0 items-baseline gap-1">
                  <span class="shrink-0 text-xs leading-none text-muted-foreground">{{ t('metrics.inbound') }}</span>
                  <TruncatedText
                    class="min-w-0 font-mono text-xs"
                    :text="row.log.request_path || EMPTY_VALUE"
                  />
                </span>
                <span class="flex min-w-0 items-baseline gap-1">
                  <span class="shrink-0 text-xs leading-none text-muted-foreground">{{ t('metrics.outbound') }}</span>
                  <TruncatedText
                    class="min-w-0 font-mono text-xs"
                    :text="row.log.upstream_endpoint || EMPTY_VALUE"
                  />
                </span>
              </div>
            </TableCell>
            <TableCell :class="[COL.ip.cls]">
              <TruncatedText
                class="font-mono text-xs"
                :text="row.log.client_ip || EMPTY_VALUE"
              />
            </TableCell>
            <TableCell :class="[COL.datetime.cls]">
              {{ formatDateTime(row.log.started_at ?? row.log.created_at) }}
            </TableCell>
          </TableRow>
      </TableBody>
      </StackTable>
    </template>
    <LoadingOverlay :active="props.loadedOnce && props.loading" />
  </div>
</template>
