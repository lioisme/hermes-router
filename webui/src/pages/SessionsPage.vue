<script setup lang="ts">
/**
 * 2026-12-13 owner brief §9: user session management.
 *
 * Lists every session with UA/IP/timestamps, marks the current one, and
 * supports partial-success batch revoke/delete.
 */
import { onMounted, ref } from 'vue'
import { t } from '@/locales'
import { authApi, type SessionDto } from '@/api'
import { formatEpochSeconds } from '@/lib/format'
import { notifySuccess } from '@/lib/notify'
import { useConfirm } from '@/composables/useConfirm'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { MonitorSmartphone } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { CardSkeleton, PageHeader } from '@/lib/components'

const { ask } = useConfirm()
const sessions = ref<SessionDto[]>([])
const selected = ref<string[]>([])
const loading = ref(true)
const busy = ref(false)

async function load(): Promise<void> {
  loading.value = true
  try {
    sessions.value = (await authApi.sessions()).data
    selected.value = selected.value.filter(id => sessions.value.some(s => s.id === id))
  }
  finally {
    loading.value = false
  }
}

function toggle(id: string, checked: boolean): void {
  selected.value = checked
    ? [...selected.value, id]
    : selected.value.filter(item => item !== id)
}

async function run(op: 'revoke' | 'delete'): Promise<void> {
  if (selected.value.length === 0 || busy.value) return
  const ok = await ask({
    title: t(op === 'revoke' ? 'sessions.revokeConfirmTitle' : 'sessions.deleteConfirmTitle'),
    body: t(op === 'revoke' ? 'sessions.revokeConfirmBody' : 'sessions.deleteConfirmBody'),
    confirmText: t(op === 'revoke' ? 'sessions.revoke' : 'sessions.delete'),
    destructive: true,
  })
  if (!ok) return
  busy.value = true
  try {
    const result = await authApi.revokeSessions(selected.value, op)
    notifySuccess(op === 'revoke' ? 'sessions.revokedOk' : 'sessions.deletedOk')
    if (result.failed > 0) {
      await load()
      return
    }
    selected.value = []
    await load()
  }
  finally {
    busy.value = false
  }
}

onMounted(load)
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('nav.sessions')"
      :subtitle="t('sessions.subtitle')"
    />

    <div class="flex flex-wrap items-center gap-2">
      <Button
        variant="outline"
        :disabled="selected.length === 0 || busy"
        data-testid="sessions-revoke"
        @click="run('revoke')"
      >
        {{ t('sessions.revokeSelected') }} ({{ selected.length }})
      </Button>
      <Button
        variant="destructive"
        :disabled="selected.length === 0 || busy"
        data-testid="sessions-delete"
        @click="run('delete')"
      >
        {{ t('sessions.deleteSelected') }} ({{ selected.length }})
      </Button>
    </div>

    <CardSkeleton v-if="loading" :rows="3" />

    <Card v-else-if="sessions.length === 0">
      <CardContent class="py-10">
        <Empty>
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="MonitorSmartphone" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('sessions.empty') }}</EmptyTitle>
            <EmptyDescription>{{ t('sessions.subtitle') }}</EmptyDescription>
          </EmptyHeader>
        </Empty>
      </CardContent>
    </Card>

    <div v-else class="flex flex-col gap-3" data-testid="sessions-list">
      <Card v-for="session in sessions" :key="session.id">
        <CardContent class="flex flex-col gap-3 py-4">
          <div class="flex items-start gap-3">
            <Checkbox
              :model-value="selected.includes(session.id)"
              :disabled="busy"
              :aria-label="session.user_agent || t('sessions.unknownUa')"
              :data-testid="`sessions-select-${session.id}`"
              @update:model-value="(value: boolean | 'indeterminate') => toggle(session.id, value === true)"
            />
            <div class="flex min-w-0 flex-1 flex-col gap-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="truncate font-medium">
                  {{ t('sessions.userAgent') }}: {{ session.user_agent || t('sessions.unknownUa') }}
                </span>
                <Badge v-if="session.current" variant="secondary">{{ t('sessions.current') }}</Badge>
                <Badge v-else-if="session.revoked_at" variant="destructive">{{ t('sessions.revoked') }}</Badge>
                <Badge v-else-if="session.active" variant="outline">{{ t('sessions.active') }}</Badge>
              </div>
              <div class="grid gap-1 text-xs text-muted-foreground sm:grid-cols-2 lg:grid-cols-4">
                <span data-testid="sessions-ip">{{ t('sessions.ip') }}: <span class="break-all font-mono">{{ session.ip || '—' }}</span></span>
                <span>{{ t('common.createdAt') }}: {{ formatEpochSeconds(session.created_at) }}</span>
                <span>{{ t('sessions.lastSeen') }}: {{ formatEpochSeconds(session.last_seen_at) }}</span>
                <span>{{ t('sessions.expires') }}: {{ formatEpochSeconds(session.expires_at) }}</span>
              </div>
              <p v-if="session.revoked_reason" class="text-xs text-muted-foreground">
                {{ t('sessions.revoked') }}: {{ session.revoked_reason }}
              </p>
            </div>
          </div>
        </CardContent>
      </Card>
    </div>
  </div>
</template>
