<script setup lang="ts">
/**
 * 会话管理(2026-12-15 令①):与凭证/用户/提供商列表同构的标准卡内表格。
 *
 * 结构 = PageHeader → Card(CardDescription + CardContent) → BatchToolbar →
 * TablePanelSkeleton / Empty / StackTable;行内动作 = RowActions(吊销/删除),
 * 批量 = BatchToolbar(无启用语义,隐藏启用钮)。移动档由 StackTable 降级卡片。
 */
import { computed, ref } from 'vue'
import { Ban, MonitorSmartphone, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { authApi, type SessionDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { formatEpochSeconds } from '@/lib/format'
import { notifyBatchResult, notifyError } from '@/lib/notify'
import { COL } from '@/lib/columns'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Empty,
  EmptyContent,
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
  LoadingOverlay,
  PageHeader,
  RowActions,
  StackTable,
  TablePanelSkeleton,
  TruncatedText,
} from '@/lib/components'

const { ask } = useConfirm()
const handle = useAsyncData(signal => authApi.sessions(signal), { arrayKey: 'data' })
const rows = computed<SessionDto[]>(() => handle.data.value?.data ?? [])
const batch = useBatchSelection(() => rows.value.map(s => s.id))
const batchBusy = ref(false)
const busy = computed(() => batchBusy.value || (handle.loading.value && handle.loadedOnce.value))

function statusOf(session: SessionDto): { text: string, variant: 'secondary' | 'destructive' | 'outline' } {
  if (session.current) return { text: t('sessions.current'), variant: 'secondary' }
  if (session.revoked_at) return { text: t('sessions.revoked'), variant: 'destructive' }
  if (session.active) return { text: t('sessions.active'), variant: 'outline' }
  return { text: t('sessions.revoked'), variant: 'destructive' }
}

async function apply(ids: string[], op: 'revoke' | 'delete'): Promise<void> {
  batchBusy.value = true
  try {
    const result = await authApi.revokeSessions(ids, op)
    notifyBatchResult(result)
    batch.clear()
    await handle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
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
  await apply([...batch.selected.value] as string[], op)
}

async function rowAction(session: SessionDto, op: 'revoke' | 'delete'): Promise<void> {
  const ok = await ask({
    title: t(op === 'revoke' ? 'sessions.revokeConfirmTitle' : 'sessions.deleteConfirmTitle'),
    body: t(op === 'revoke' ? 'sessions.revokeConfirmBody' : 'sessions.deleteConfirmBody'),
    confirmText: t(op === 'revoke' ? 'sessions.revoke' : 'sessions.delete'),
    destructive: true,
  })
  if (!ok) return
  await apply([session.id], op)
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('nav.sessions')"
      :subtitle="t('sessions.subtitle')"
    />

    <Card data-testid="sessions-table">
      <CardContent class="flex flex-col gap-4">
        <BatchToolbar
          v-if="rows.length > 0"
          :count="batch.count.value"
          :busy="busy"
          :hide-enable="true"
          :labels="{
            disable: t('sessions.revokeSelected'),
            delete: t('sessions.deleteSelected'),
          }"
          @action="runBatch"
          @clear="batch.clear()"
        />

        <div class="relative">
          <TablePanelSkeleton
            v-if="handle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="8"
            :toolbar="false"
            :pager="false"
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
            <EmptyContent>
              <Button variant="ghost" size="sm" @click="handle.run">
                {{ t('common.retry') }}
              </Button>
            </EmptyContent>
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
                  <TableHead :class="COL.text.cls" data-col-display="identity">{{ t('sessions.userAgent') }}</TableHead>
                  <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('sessions.ip') }}</TableHead>
                  <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('common.createdAt') }}</TableHead>
                  <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('sessions.lastSeen') }}</TableHead>
                  <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('sessions.expires') }}</TableHead>
                  <TableHead :class="COL.action.cls"><span class="sr-only">{{ t('marketing.colActions') }}</span></TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow
                  v-for="session in rows"
                  :key="session.id"
                  v-memo="[session, busy]"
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
                  <TableCell :class="COL.text.cls">
                    <div class="flex min-w-0 flex-col gap-1">
                      <TruncatedText :text="session.user_agent || t('sessions.unknownUa')" class="text-sm font-medium" />
                      <Badge :variant="statusOf(session).variant" class="w-fit text-2xs">
                        {{ statusOf(session).text }}
                      </Badge>
                    </div>
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <span class="font-mono break-all" data-testid="sessions-ip">{{ session.ip || '—' }}</span>
                  </TableCell>
                  <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(session.created_at) }}</TableCell>
                  <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(session.last_seen_at) }}</TableCell>
                  <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(session.expires_at) }}</TableCell>
                  <TableCell :class="COL.action.cls">
                    <RowActions
                      :items="[
                        { key: 'revoke', label: t('sessions.revoke'), icon: Ban, onSelect: () => rowAction(session, 'revoke') },
                        { key: 'delete', label: t('sessions.delete'), icon: Trash2, destructive: true, onSelect: () => rowAction(session, 'delete') },
                      ]"
                    />
                  </TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
          </div>

          <LoadingOverlay :active="handle.loadedOnce.value && handle.loading.value" />
        </div>
      </CardContent>
    </Card>
  </div>
</template>
