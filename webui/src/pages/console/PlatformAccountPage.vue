<script setup lang="ts">
/**
 * 平台账户（AURUM_V2 D7；业主令②；FERRUM_V1 D6 改判；**UNTRINILIUM_V1 D3 再构**）。
 *
 * 平台账户 = 本实例唯一财务交易对手（账本科目集合），不是上游连接。
 * UNTRITRIUM 批2（Q2 改判，2026-11-17）：两 Tab 更名 **资金总览 `overview`** /
 * **交易流水 `ledger`**（废除「对公账户/看板/全站钱包流水」旧命名）：
 *  1. **资金总览** `overview` = 平台账户钱包卡 + 收入/成本/毛利 + 待办三卡（待审
 *     提现 / 待批铸币 / 账实差异）+ 科目余额表 + 对账状态 + 平台账本流水；
 *  2. **交易流水** `ledger` = `PlatformWalletLedgerPanel`
 *     （全部用户钱包交易，`GET /admin/wallet/transactions`，统一流水表业务件）。
 * Tab 深链化 = `useTabView`（`?view=`；原本地 ref 不保深链的缺口随批收口）。
 * 本页保持 ledger 域纯度：金额呈现走 `formatDeltaUsd`/`formatUsd`，用户钱包
 * kind 词典（walletKind）只住在流水面板件内（money-delta 判据）。
 */
import { computed, onMounted, ref } from 'vue'
import { platformAccountApi, paymentAdminApi } from '@/api'
import type {
  PlatformAccountSummary,
  PlatformTransaction,
  PlatformWalletView,
} from '@/api'
import { notifyError, notifySuccess } from '@/lib/notify'
import { useUiStore } from '@/stores/ui'
import { formatDateTime } from '@/lib/format'
import { formatDeltaUsd, formatUsd } from '@/lib/money'
import { toneOf } from '@/lib/tone'
import { t, type MessageKey } from '@/locales'
import { useTabView } from '@/composables/useTabView'
import { CardSkeleton, CopyButton, LoadingButton, LoadingOverlay, PageHeader, PagerBar, PlatformWalletLedgerPanel, StackTable, StatCards, TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty'

const TABS = ['overview', 'ledger'] as const
const { tab } = useTabView(TABS, 'overview')
const ui = useUiStore()
const loading = ref(false)
// WO-166 令④:首载骨架与内容互斥(禁 null/0/[] 首帧直渲「$0/未对账」)。
const loadedOnce = ref(false)
const summary = ref<PlatformAccountSummary | null>(null)
const transactions = ref<PlatformTransaction[]>([])
const transactionTotal = ref(0)
// WO-123 令⑨:流水表接分页器(后端 /admin/platform-account/transactions 本就支持 page/page_size)
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })

// UNTRINILIUM_V1 D3(令⑤):待办两卡(资金动线在办事项;均为既有管理端点计数)
const pendingWithdrawals = ref(0)
const pendingMints = ref(0)

// RUTHERFORDIUM D4(RT-C10,令④):平台账户(标准钱包;负余额 = 透支语义)
const wallet = ref<PlatformWalletView | null>(null)
const injectAmount = ref('')
const injectMemo = ref('')
const injectBusy = ref(false)

async function loadWallet() {
  try {
    wallet.value = await platformAccountApi.wallet()
  }
  catch (e) {
    notifyError(e, 'platformAccount.walletLoadFailed')
  }
}

async function inject() {
  const usd = Number(injectAmount.value)
  if (!Number.isFinite(usd) || usd <= 0) {
    notifyError(new Error('invalid'), 'platformAccount.walletInvalidAmount')
    return
  }
  injectBusy.value = true
  try {
    await platformAccountApi.inject(Math.round(usd * 1_000_000), injectMemo.value.trim())
    notifySuccess('platformAccount.walletInjected')
    injectAmount.value = ''
    injectMemo.value = ''
    await loadWallet()
  }
  catch (e) {
    notifyError(e, 'platformAccount.walletInjectFailed')
  }
  finally {
    injectBusy.value = false
  }
}

async function raiseLimit() {
  const usd = Number(injectAmount.value)
  if (!Number.isFinite(usd) || usd < 0) {
    notifyError(new Error('invalid'), 'platformAccount.walletInvalidAmount')
    return
  }
  try {
    await platformAccountApi.setNegativeLimit(Math.round(usd * 1_000_000))
    notifySuccess('platformAccount.walletLimitSet')
    await loadWallet()
  }
  catch (e) {
    notifyError(e, 'platformAccount.walletLimitFailed')
  }
}

const platformAccounts = computed(() =>
  summary.value?.accounts.filter(a => a.code.startsWith('PLATFORM_') || a.code === 'PSP_CLEARING') ?? [],
)

async function loadKanban() {
  loading.value = true
  try {
    const [s, tx] = await Promise.all([
      platformAccountApi.summary(),
      platformAccountApi.transactions(page.value, pageSize.value),
    ])
    summary.value = s
    transactions.value = tx.transactions
    transactionTotal.value = tx.total
    // 待办计数:失败不阻塞总览主体(计数位显示 0;真实失败由 notify 提示)。
    // UNTRITRIUM 批2 修潜伏缺陷:提现端点 status 闭集 = requested/paid/rejected,
    // 旧传 'pending' 恒 400 被 catch 吞 ⇒ 「待审提现」计数永远 0(端点实证 200)。
    const [w, m] = await Promise.all([
      paymentAdminApi.listWithdrawals('requested', 1, 1).catch(() => null),
      paymentAdminApi.listMintRequests('pending', 1, 1).catch(() => null),
    ])
    pendingWithdrawals.value = w?.total ?? 0
    pendingMints.value = m?.total ?? 0
    await loadWallet()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
    loadedOnce.value = true
  }
}

// UNTRIHEXIUM_V1 令⑩(2026-11-19):流水金额 = **净额(贷 − 借)带符号** ——
// 旧形态只对 debit 求和(无符号、贷方不可见,可读性差的根因之一);
// 色调走方向语义单源 tone(收入红/支出绿,红涨绿跌令③口径)。
// WO-153 令①(前端零本地全量聚合):行净额只算**一次**(旧形态 `entryAmount` 与
// `entryTone` 各 reduce 一遍 = 每行每渲染两趟)。作用域仍是**本页行集**(页宽有界),
// 不做跨请求聚合 —— 聚合口径一律服务端直出。
const netByTx = computed(() => {
  const map = new Map<number, number>()
  for (const tx of transactions.value) {
    map.set(tx.id, tx.entries.reduce((s, e) => s + (e.direction === 'credit' ? e.amount : -e.amount), 0))
  }
  return map
})

function entryAmount(tx: PlatformTransaction): string {
  return formatDeltaUsd(netByTx.value.get(tx.id) ?? 0)
}

function entryTone(tx: PlatformTransaction): string {
  const net = netByTx.value.get(tx.id) ?? 0
  return toneOf(net > 0 ? 'income' : net < 0 ? 'expense' : 'neutral')
}

// 令⑧/令⑩:翻页只刷流水(旧 loadKanban 四路全拉 = 违规整板块刷新)
async function loadTransactions() {
  loading.value = true
  try {
    const tx = await platformAccountApi.transactions(page.value, pageSize.value)
    transactions.value = tx.transactions
    transactionTotal.value = tx.total
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

onMounted(loadKanban)
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('platformAccount.title')" :subtitle="t('platformAccount.description')" />

    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger value="overview">
          {{ t('platformAccount.overview') }}
        </TabsTrigger>
        <TabsTrigger value="ledger">
          {{ t('platformAccount.ledger') }}
        </TabsTrigger>
      </TabsList>

      <!-- ── Tab 1 资金总览 ──────────────────────────────────────────── -->
      <TabsContent value="overview">
        <div v-if="!loadedOnce" class="flex flex-col gap-4">
          <CardSkeleton :rows="1" />
          <StatCards :items="[]" loading :skeleton-count="3" />
          <CardSkeleton :rows="4" />
        </div>
        <div v-else class="flex flex-col gap-4">
          <LoadingOverlay :active="loading" />
          <!-- RUTHERFORDIUM D4(RT-C10,令④):平台账户卡(标准钱包;负余额显式) -->
          <Card data-testid="platform-wallet-card">
            <CardHeader class="pb-2">
              <CardDescription>{{ t('platformAccount.walletTitle') }}</CardDescription>
              <CardTitle
                class="text-2xl tabular-nums"
                :class="(wallet?.balance_micros ?? 0) < 0 ? 'text-destructive' : ''"
              >
                {{ formatUsd((wallet?.balance_micros ?? 0) / 1_000_000) }}
              </CardTitle>
              <CardDescription>
                {{ t('platformAccount.walletLimit') }}:
                {{ formatUsd((wallet?.negative_limit_micros ?? 0) / 1_000_000) }}
                <span v-if="(wallet?.balance_micros ?? 0) < 0" class="text-destructive">
                  {{ t('platformAccount.walletOverdraft') }}
                </span>
              </CardDescription>
            </CardHeader>
            <CardContent class="flex flex-wrap items-end gap-2">
              <div class="w-40 max-w-full">
                <Input
                  v-model="injectAmount"
                  class="h-8 tabular-nums"
                  :placeholder="t('platformAccount.walletAmountUsd')"
                  data-testid="wallet-amount"
                >
                </Input>
              </div>
              <LoadingButton size="sm" :loading="injectBusy" data-testid="wallet-inject" @click="inject">
                {{ t('platformAccount.walletInject') }}
              </LoadingButton>
              <LoadingButton size="sm" variant="ghost" :loading="injectBusy" data-testid="wallet-set-limit" @click="raiseLimit">
                {{ t('platformAccount.walletSetLimit') }}
              </LoadingButton>
            </CardContent>
            <!-- UNTRIHEXIUM_V1 令⑩(2026-11-19):平台钱包卡内「最近流水」块整删 ——
                 业主令⑩ 逐字「平台钱包板块要求不要显示下面的最近的流水等几乎没有
                 实用意义的内容」;流水唯一住址 = 本 Tab 账本流水表 + 交易流水 Tab。 -->
          </Card>

          <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            <Card>
              <CardHeader class="pb-2">
                <CardDescription>{{ t('platformAccount.revenue') }}</CardDescription>
                <CardTitle class="text-2xl tabular-nums">
                  {{ formatUsd(summary?.revenue ?? 0) }}
                </CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader class="pb-2">
                <CardDescription>{{ t('platformAccount.cost') }}</CardDescription>
                <CardTitle class="text-2xl tabular-nums">
                  {{ formatUsd(summary?.cost ?? 0) }}
                </CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader class="pb-2">
                <CardDescription>{{ t('platformAccount.margin') }}</CardDescription>
                <CardTitle class="text-2xl tabular-nums">
                  {{ formatUsd(summary?.margin ?? 0) }}
                </CardTitle>
              </CardHeader>
            </Card>
          </div>

          <!-- UNTRINILIUM_V1 D3(令⑤):待办两卡(资金动线在办事项) -->
          <div class="grid gap-3 sm:grid-cols-2" data-testid="platform-todo-cards">
            <Card>
              <CardHeader class="pb-2">
                <CardDescription>{{ t('platformAccount.todoWithdrawals') }}</CardDescription>
                <CardTitle class="text-2xl tabular-nums">
                  {{ pendingWithdrawals }}
                </CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader class="pb-2">
                <CardDescription>{{ t('platformAccount.todoMints') }}</CardDescription>
                <CardTitle class="text-2xl tabular-nums">
                  {{ pendingMints }}
                </CardTitle>
              </CardHeader>
            </Card>
          </div>

          <Card>
            <CardHeader>
              <CardTitle>
                {{ t('platformAccount.accounts') }}
              </CardTitle>
              <CardDescription>
                {{ t('platformAccount.trialDifference') }}:
                {{ formatUsd(summary?.trial_balance.difference ?? 0) }}
              </CardDescription>
            </CardHeader>
            <CardContent>
              <StackTable caption="platform-accounts">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('platformAccount.code') }}</TableHead>
                    <TableHead :class="COL.name.cls" data-col-display="metric">{{ t('platformAccount.name') }}</TableHead>
                    <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('platformAccount.type') }}</TableHead>
                    <TableHead :class="COL.num.cls" data-col-display="metric">
                      {{ t('platformAccount.balance') }}
                    </TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="a in platformAccounts" :key="a.code">
                    <TableCell :class="COL.name.cls" class="font-mono text-xs">
                      <TruncatedText :text="a.code" />
                    </TableCell>
                    <TableCell :class="COL.name.cls"><TruncatedText :text="a.name" /></TableCell>
                    <!-- 令⑩:科目类型本地化徽标(原英文枚举串直出) -->
                    <TableCell :class="COL.badge.cls">
                      <Badge variant="outline">{{ t(`platformAccount.accountType.${a.account_type}` as MessageKey) }}</Badge>
                    </TableCell>
                    <TableCell :class="COL.num.cls">
                      {{ formatUsd(a.balance) }}
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
            </CardContent>
          </Card>

          <!-- 平台账本流水(原「流水」Tab 完整表保留为资金总览区块) -->
          <Card>
            <CardHeader>
              <CardTitle>
                {{ t('platformAccount.transactions') }}
              </CardTitle>
              <CardDescription>{{ t('platformAccount.transactionsDesc', { n: transactionTotal }) }}</CardDescription>
            </CardHeader>
            <CardContent>
              <Empty v-if="!loading && transactions.length === 0">
                <EmptyHeader>
                  <EmptyTitle>{{ t('platformAccount.emptyTransactions') }}</EmptyTitle>
                  <EmptyDescription>{{ t('platformAccount.transactionsDesc', { n: 0 }) }}</EmptyDescription>
                </EmptyHeader>
              </Empty>
              <StackTable v-else caption="platform-transactions">
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('platformAccount.txnNo') }}</TableHead>
                    <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('platformAccount.txnType') }}</TableHead>
                    <TableHead :class="COL.text.cls" data-col-display="mono">{{ t('platformAccount.ref') }}</TableHead>
                    <TableHead :class="COL.num.cls" data-col-display="metric">
                      {{ t('platformAccount.amount') }}
                    </TableHead>
                    <TableHead :class="COL.datetime.cls" data-col-display="metric-wide">{{ t('common.createdAt') }}</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <TableRow v-for="tx in transactions" :key="tx.id">
                    <TableCell :class="COL.name.cls">
                      <TruncatedText :text="tx.txn_no" class="font-mono text-xs" />
                    </TableCell>
                    <!-- 令⑩:类型本地化徽标(原英文枚举串直出) -->
                    <TableCell :class="COL.badge.cls">
                      <Badge variant="outline">{{ t(`platformAccount.platformTxnKind.${tx.txn_type}` as MessageKey) }}</Badge>
                    </TableCell>
                    <!-- 令⑩:引用截断 + 就地复制 -->
                    <TableCell :class="COL.text.cls">
                      <span class="flex min-w-0 items-center gap-1">
                        <TruncatedText :text="tx.ref_id" class="font-mono text-xs" />
                        <CopyButton :text="tx.ref_id" />
                      </span>
                    </TableCell>
                    <!-- 令⑩:净额带符号 + 方向色调(原 debit 合计无符号) -->
                    <TableCell :class="[COL.num.cls, 'font-mono', entryTone(tx)]">
                      {{ entryAmount(tx) }}
                    </TableCell>
                    <TableCell :class="[COL.datetime.cls, 'text-muted-foreground']">
                      {{ formatDateTime(tx.created_at) }}
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
              <PagerBar
                class="mt-4"
                :page="page"
                :page-size="pageSize"
                :total="transactionTotal"
                @update:page="(p: number) => { page = p; void loadTransactions() }"
                @update:page-size="(s2: number) => { pageSize = s2; void loadTransactions() }"
              />
            </CardContent>
          </Card>
        </div>
      </TabsContent>

      <!-- ── Tab 2 交易流水(UNTRITRIUM 批2;独立业务件,kind 词典单源在其内)── -->
      <TabsContent value="ledger">
        <PlatformWalletLedgerPanel />
      </TabsContent>
    </Tabs>
  </div>
</template>
