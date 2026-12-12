<script setup lang="ts">
/**
 * 用量日明细表（**DUBNIUM_V1 D7(第一百零二次业主令⑩)**：用量总览 ⇄ 全局用量
 * 「用量明细」两板块**共用本件** —— 旧形态两份平行实现（五列表头 + 行格 +
 * 骨架/错误/空四相位逐行对偶），任何列改动需双点同步且已发生过双点漂移
 * （TERBIUM D1 列头/表体指鹿为马即其果）。
 *
 * 列契约（TERBIUM D1 定谳，SAMARIUM D1 METRIC_RUN 同轨子序）：
 *   time → requests → successRate → tokens → cost。
 *
 * 宿主注入：`rows`（`UsageDayPoint[]`）+ `loading/error/loadedOnce` 相位 +
 * `test-id`（UNTRITRIUM 批2 令⑦:错误态零重试钮）。窗口语义（近 7 天 / 近 14 天倒序、
 * 随筛选联动）归宿主取数，本件不感知。
 */
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t, type MessageKey } from '@/locales'
import type { UsageDayPoint } from '@/api'
import { COL } from '@/lib/columns'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatPercent } from '@/lib/format'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { StackTable, TokenUsageCell, LoadingOverlay } from '@/lib/components'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'

const props = withDefaults(defineProps<{
  rows: UsageDayPoint[]
  loading?: boolean
  loadedOnce?: boolean
  error?: boolean
  testId?: string
  /** 空态词面键（两宿主同词 `usageKpi.empty`） */
  emptyKey?: MessageKey
}>(), {
  loading: false,
  loadedOnce: false,
  error: false,
  testId: 'usage-daily-detail',
  emptyKey: 'usageKpi.empty',
})
</script>

<template>
  <div class="relative">
    <!-- 骨架仅首载（CRAFT_V1 D10 常驻渲染律；窗口天数由宿主数据驱动，骨架行数随之） -->
    <TablePanelSkeleton
      v-if="props.loading"
      bare
      :gap="0"
      :rows="Math.max(props.rows.length, 7)"
      :toolbar="false"
      :pager="false"
    />
    <!-- SPECTRUM D7:错误/空双分(UNTRITRIUM 批2 令⑦:错误态零重试钮;toast 已通知) -->
    <Empty v-else-if="props.error" class="py-10">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
      </EmptyHeader>
    </Empty>
    <Empty v-else-if="props.rows.length === 0" class="py-10">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="Inbox" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t(props.emptyKey) }}</EmptyTitle>
      </EmptyHeader>
    </Empty>
    <!-- 列契约五列(time → requests → successRate → tokens → cost);行值 tabular-nums -->
    <StackTable
      v-else
      :data-testid="props.testId"
      data-list-exempt="metrics-only: time-aggregated rows"
    >
      <TableHeader>
        <TableRow>
          <TableHead :class="COL.datetime.cls" data-col-display="metric">{{ t('metrics.time') }}</TableHead>
          <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('metrics.requests') }}</TableHead>
          <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('metrics.successRate') }}</TableHead>
          <TableHead :class="COL.metric.cls" data-col-display="metric">{{ t('metrics.tokens') }}</TableHead>
          <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('metrics.cost') }}</TableHead>
        </TableRow>
      </TableHeader><TableBody>
        <TableRow
          v-for="row in props.rows"
          :key="row.date"
        >
          <TableCell :class="COL.datetime.cls">
            {{ row.date }}
          </TableCell>
          <TableCell :class="COL.num.cls">
            <span class="tabular-nums">{{ formatNumber(row.calls) }}</span>
          </TableCell>
          <TableCell :class="COL.num.cls">
            <span class="tabular-nums">{{ formatPercent(row.success_rate) }}</span>
          </TableCell>
          <TableCell :class="COL.metric.cls">
            <TokenUsageCell
              :total="row.total_tokens"
              :prompt="row.prompt_tokens"
              :completion="row.completion_tokens"
              :cached="row.cached_tokens"
            />
          </TableCell>
          <TableCell :class="COL.num.cls">
            <span class="tabular-nums">{{ formatUsd(row.cost) }}</span>
          </TableCell>
        </TableRow>
      </TableBody>
    </StackTable>
    <LoadingOverlay :active="props.loadedOnce && props.loading" />
  </div>
</template>
