<script setup lang="ts">
/**
 * T5(2026-12-15 令⑤):会话管理 = 标准表格 + 批量多选。
 *
 * 与凭证/用户/提供商列表同构:StackTable + useBatchSelection + BatchToolbar +
 * BatchRowCheckbox + TablePanelSkeleton;移动档由 StackTable 自动降级卡片。
 */
import { computed } from 'vue'
import { MonitorSmartphone, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { authApi, type SessionDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { formatEpochSeconds } from '@/lib/format'
import { notifyBatchResult } from '@/lib/notify'
import { COL } from '@/lib/columns'
import { Badge } from '@/components/ui/badge'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import {
  BatchRowCheckbox,
  BatchToolbar,
  PageHeader,
  StackTable,
  TablePanelSkeleton,
} from '@/lib/components'

const { ask } = useConfirm()
const handle = useAsyncData(signal => authApi.sessions(signal), { arrayKey: 'data' })
const rows = computed<SessionDto[]>(() => handle.data.value?.data ?? [])
const batch = useBatchSelection(() => rows.value.map(s => s.id))
const busy = computed(() => handle.loading.value && handle.loadedOnce.value)

function statusOf(session: SessionDto): { text: string, variant: 'secondary' | 'destructive' | 'outline' } {
  if (session.current) return { text: t('sessions.current'), variant: 'secondary' }
  if (session.revoked_at) return { text: t('sessions.revoked'), variant: 'destructive' }
  if (session.active) return { text: t('sessions.active'), variant: 'outline' }
  return { text: t('sessions.revoked'), variant: 'destructive' }
}

async function runBatch(kind: 'enable' | 'disable' | 'delete'): Promise<void> {
  if (kind === 'enable' || batch.count.value === 0) return
  const op = kind === 'delete' ? 'delete' : 'revoke'
  const ok = await ask({
    title: t(op === 'revoke' ? 'sessions.revokeConfirmTitle' : 'sessions.deleteConfirmTitle'),
    body: t(op === 'revoke' ? 'sessions.revokeConfirmBody' : 'sessions.deleteConfirmBody'),
    confirmText: t(op === 'revoke' ? 'sessions.revoke' : 'sessions.delete'),
    destructive: true,
  })
  if (!ok) return
  const ids = [...batch.selected.value] as string[]
  const result = await authApi.revokeSessions(ids, op)
  notifyBatchResult(result)
  batch.clear()
  await handle.run()
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('nav.sessions')"
      :subtitle="t('sessions.subtitle')"
    />

    <div
      v-if="rows.length > 0"
      class="flex flex-wrap items-center gap-2"
    >
      <BatchToolbar
        :count="batch.count.value"
        :busy="busy"
        :labels="{
          disable: t('sessions.revokeSelected'),
          delete: t('sessions.deleteSelected'),
        }"
        @action="runBatch"
        @clear="batch.clear()"
      />
    </div>

    <TablePanelSkeleton
      v-if="handle.phase.value === 'loading'"
      bare
      :gap="4"
      :rows="8"
    />

    <Empty
      v-else-if="handle.error.value"
      class="py-10"
      data-testid="sessions-error"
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
      data-testid="sessions-empty"
    >
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="MonitorSmartphone" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('sessions.empty') }}</EmptyTitle>
        <EmptyDescription>{{ t('sessions.subtitle') }}</EmptyDescription>
      </EmptyHeader>
    </Empty>

    <div v-else data-testid="sessions-list">
      <StackTable :caption="t('nav.sessions')">
        <TableHeader>
          <TableRow>
            <TableHead :class="COL.check.cls">
              <Checkbox
                :model-value="batch.allSelected.value || (batch.someSelected.value ? 'indeterminate' : false)"
                :aria-label="t('batch.selectAll')"
                :disabled="busy"
                data-testid="sessions-select-all"
                @update:model-value="batch.toggleAll()"
              />
            </TableHead>
            <TableHead :class="COL.badge.cls">{{ t('common.status') }}</TableHead>
            <TableHead :class="COL.text.cls">{{ t('sessions.userAgent') }}</TableHead>
            <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('sessions.ip') }}</TableHead>
            <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('common.createdAt') }}</TableHead>
            <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('sessions.lastSeen') }}</TableHead>
            <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('sessions.expires') }}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow
            v-for="session in rows"
            :key="session.id"
            v-memo="[session, batch.selected.value.has(session.id), busy]"
          >
            <TableCell :class="COL.check.cls">
              <BatchRowCheckbox
                :ids="batch.selected.value"
                :id="session.id"
                :label="session.user_agent || t('sessions.unknownUa')"
                :disabled="busy"
                :data-testid="`sessions-select-${session.id}`"
                @toggle="batch.toggle(session.id)"
              />
            </TableCell>
            <TableCell :class="COL.badge.cls">
              <Badge :variant="statusOf(session).variant">{{ statusOf(session).text }}</Badge>
            </TableCell>
            <TableCell :class="COL.text.cls">
              <span class="truncate">
                {{ session.user_agent || t('sessions.unknownUa') }}
              </span>
            </TableCell>
            <TableCell :class="COL.text.cls">
              <span class="font-mono break-all" data-testid="sessions-ip">{{ session.ip || '—' }}</span>
            </TableCell>
            <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(session.created_at) }}</TableCell>
            <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(session.last_seen_at) }}</TableCell>
            <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(session.expires_at) }}</TableCell>
          </TableRow>
        </TableBody>
      </StackTable>
    </div>
  </div>
</template>
