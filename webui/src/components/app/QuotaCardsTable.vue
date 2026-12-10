<script setup lang="ts">
/**
 * WO-162(令③):额度卡列表业务件(用户面「我的额度卡」与管理面「已发卡」同件同款)。
 *
 * 卡片状态 = 服务端派生(active/exhausted/expired/revoked;零前端阈值);
 * 用量进度吃官方 `ui/progress`;模型名取发卡快照(删模型后仍可读)。
 */
import { t, type MessageKey } from '@/locales'
import { COL } from '@/lib/columns'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { formatNumber } from '@/lib/money'
import { StackTable, TruncatedText } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Progress } from '@/components/ui/progress'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import type { QuotaCardDto } from '@/api'

const props = withDefaults(defineProps<{
  rows: QuotaCardDto[]
  /** 管理面:追加「用户」列 */
  showUser?: boolean
}>(), { showUser: false })

const emit = defineEmits<{ (e: 'select', card: QuotaCardDto): void }>()

/** 状态词表(Static 映射:动态键禁裸拼) */
const STATUS_KEY: Record<QuotaCardDto['status'], MessageKey> = {
  active: 'rewards.status.active',
  exhausted: 'rewards.status.exhausted',
  expired: 'rewards.status.expired',
  revoked: 'rewards.status.revoked',
}

function pct(card: QuotaCardDto): number {
  if (card.tokens_total <= 0) return 0
  return Math.min(100, Math.round((card.tokens_used / card.tokens_total) * 100))
}

function statusVariant(status: QuotaCardDto['status']): 'default' | 'secondary' | 'destructive' | 'outline' {
  if (status === 'active') return 'default'
  if (status === 'revoked') return 'destructive'
  return 'secondary'
}

function modelNames(card: QuotaCardDto): string {
  return card.models.length ? card.models.map(m => m.name).join(', ') : EMPTY_VALUE
}
</script>

<template>
  <StackTable :caption="t('rewards.cards.title')">
    <TableHeader>
      <TableRow>
        <TableHead
          :class="COL.name.cls"
          data-col-display="identity"
        >
          {{ t('rewards.cards.colCard') }}
        </TableHead>
        <TableHead
          v-if="props.showUser"
          :class="COL.text.cls"
        >
          {{ t('rewards.cards.colUser') }}
        </TableHead>
        <TableHead :class="COL.text.cls" data-col-priority="secondary">
          {{ t('rewards.cards.colModels') }}
        </TableHead>
        <TableHead :class="COL.metric.cls">
          {{ t('rewards.cards.colUsage') }}
        </TableHead>
        <TableHead :class="COL.datetime.cls" data-col-priority="secondary">
          {{ t('rewards.cards.colExpiry') }}
        </TableHead>
        <TableHead :class="COL.badge.cls">
          {{ t('rewards.cards.colStatus') }}
        </TableHead>
        <TableHead :class="COL.action.cls">
          <span class="sr-only">{{ t('rewards.cards.detail') }}</span>
        </TableHead>
      </TableRow>
    </TableHeader>
    <TableBody>
      <TableRow
        v-for="card in props.rows"
        :key="card.card_uid"
      >
        <TableCell :class="COL.name.cls">
          <div class="flex min-w-0 flex-col">
            <TruncatedText :text="card.title || card.card_uid" />
            <span class="text-xs text-muted-foreground">{{ card.card_uid }}</span>
          </div>
        </TableCell>
        <TableCell
          v-if="props.showUser"
          :class="COL.text.cls"
        >
          <TruncatedText :text="card.username || card.user_id || EMPTY_VALUE" />
        </TableCell>
        <TableCell :class="COL.text.cls">
          <TruncatedText :text="modelNames(card)" />
        </TableCell>
        <TableCell :class="COL.metric.cls">
          <div class="flex w-full flex-col gap-1">
            <Progress
              :model-value="pct(card)"
              class="h-1.5"
            />
            <span class="text-xs tabular-nums text-muted-foreground">
              {{ formatNumber(card.tokens_used) }} / {{ formatNumber(card.tokens_total) }}
            </span>
          </div>
        </TableCell>
        <TableCell :class="COL.datetime.cls">
          {{ card.expires_at ? formatDateTime(card.expires_at) : t('rewards.cards.noExpiry') }}
        </TableCell>
        <TableCell :class="COL.badge.cls">
          <Badge :variant="statusVariant(card.status)">
            {{ t(STATUS_KEY[card.status]) }}
          </Badge>
        </TableCell>
        <TableCell :class="COL.action.cls">
          <Button
            variant="ghost"
            size="sm"
            @click="emit('select', card)"
          >
            {{ t('rewards.cards.detail') }}
          </Button>
        </TableCell>
      </TableRow>
    </TableBody>
  </StackTable>
</template>
