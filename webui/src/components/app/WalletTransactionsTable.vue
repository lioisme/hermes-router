<script setup lang="ts">
/**
 * 统一钱包流水表（UNTRITRIUM 批2 B2；业主令③「流水明细要求是同一个数据表，
 * 两个板块的设计要求一致」）：管理面（平台账户·交易流水 Tab）与用户面（钱包页）
 * 同一件同款。列序 FRANCIUM 单源 = 类型→金额→余额→时间→说明（showUser 时前置
 * 「用户」identity 列）；kind 词条/徽标单源 = `lib/walletKind`，正负着色单源 =
 * `lib/tone.amountToneOf`（红涨绿跌），金额呈现 = `formatSignedUsd`。
 * 纯表格件：数据加载 / 空态 / 错误态 / 分页归宿主。
 */
import { t } from '@/locales'
import type { WalletTransactionDto } from '@/api'
import { EMPTY_VALUE, amountToneOf, formatDateTime, formatEpochSeconds } from '@/lib/format'
import { formatSignedUsd, walletKindVisual } from '@/lib/domain/walletKind'
import { formatUsd } from '@/lib/money'
import { StackTable, TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { Badge } from '@/components/ui/badge'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'

/** 行类型 = 管理面 `AdminWalletTransaction` 与用户面 `WalletTransactionDto` 的
 * 公共投影（created_at 两面异型：admin = epoch 秒 / user = RFC3339，timeOf 兜住）。 */
export interface WalletTxRow {
  id: number
  kind: WalletTransactionDto['kind']
  amount: number
  balance_after: number
  memo?: string | null
  ref_id?: string | null
  created_at: number | string
  username?: string | null
  user_id?: string | number | null
}

defineProps<{
  rows: WalletTxRow[]
  /** 管理面：前置「用户」identity 列 */
  showUser?: boolean
  /** StackTable caption（移动端卡片语义） */
  caption?: string
}>()

function timeOf(r: WalletTxRow): string {
  return typeof r.created_at === 'number' ? formatEpochSeconds(r.created_at) : formatDateTime(r.created_at)
}
</script>

<template>
  <StackTable :caption="caption">
    <TableHeader>
      <TableRow>
        <TableHead v-if="showUser" :class="COL.name.cls" data-col-display="identity">
          {{ t('platformAccount.ledgerUser') }}
        </TableHead>
        <TableHead :class="COL.name.cls" data-col-display="metric">{{ t('aurum.wallet.colKind') }}</TableHead>
        <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('aurum.wallet.colAmount') }}</TableHead>
        <TableHead :class="COL.num.cls" data-col-display="metric" data-col-priority="secondary">{{ t('aurum.wallet.colBalanceAfter') }}</TableHead>
        <TableHead :class="COL.datetime.cls" data-col-display="metric-wide" data-col-priority="secondary">{{ t('aurum.wallet.colTime') }}</TableHead>
        <TableHead :class="COL.text.cls" data-col-display="metric" data-col-priority="secondary">{{ t('aurum.wallet.colMemo') }}</TableHead>
      </TableRow>
    </TableHeader>
    <TableBody>
      <TableRow v-for="tx in rows" :key="tx.id" data-testid="wallet-tx-row">
        <TableCell v-if="showUser" :class="COL.name.cls">
          <TruncatedText :text="tx.username ?? String(tx.user_id ?? '')" />
        </TableCell>
        <TableCell :class="COL.name.cls">
          <Badge :variant="walletKindVisual(tx.kind).variant" class="w-fit">
            {{ t(walletKindVisual(tx.kind).labelKey) }}
          </Badge>
        </TableCell>
        <TableCell :class="[COL.num.cls, 'font-mono', amountToneOf(tx.kind, tx.amount)]">
          {{ formatSignedUsd(tx.kind, tx.amount) }}
        </TableCell>
        <TableCell :class="`${COL.num.cls} font-mono`">
          {{ formatUsd(tx.balance_after) }}
        </TableCell>
        <TableCell :class="[COL.datetime.cls, 'text-muted-foreground']">
          {{ timeOf(tx) }}
        </TableCell>
        <TableCell :class="COL.text.cls">
          <TruncatedText :text="tx.memo || tx.ref_id || EMPTY_VALUE" />
        </TableCell>
      </TableRow>
    </TableBody>
  </StackTable>
</template>
