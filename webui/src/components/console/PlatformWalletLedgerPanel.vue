<script setup lang="ts">
/**
 * 交易流水面板（UNTRINILIUM_V1 D3 建；UNTRITRIUM 批2 Q2 改判命名）：
 * 平台账户「资金总览 + 交易流水」两 Tab 的第二 Tab —— 全部用户钱包交易
 * （`GET /admin/wallet/transactions`），类型等值 + 用户名模糊筛选 + 分页。
 *
 * 独立业务件 = 组件工厂契约（页面经 `@/lib/components` 消费）；表体上收
 * `WalletTransactionsTable` 统一件（UNTRITRIUM 批2 B2：两板块同表同款，
 * kind 词条/着色单源随件）；本件只承载筛选 + 分页 + 空态。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useTimeoutFn } from '@vueuse/core'
import { platformAccountApi } from '@/api'
import type { AdminWalletTransaction } from '@/api'
import { SEARCH_DEBOUNCE_MS } from '@/lib/list'
import { notifyError } from '@/lib/notify'
import { useUiStore } from '@/stores/ui'
import { t } from '@/locales'
import { WALLET_KINDS } from '@/lib/domain/walletKind'
import type { AcceptableValue } from '@/components/ui/select'
import { FilterBar, LoadingOverlay, PagerBar, SearchInput, WalletTransactionsTable } from '@/lib/components'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'

const ui = useUiStore()
const loading = ref(false)
const loadedOnce = ref(false)
const error = ref(false)
const rows = ref<AdminWalletTransaction[]>([])
const total = ref(0)
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const kind = ref('')
const query = ref('')
/** 类型筛选闭集 = `lib/walletKind.ts::WALLET_KINDS` 单源（UNHEXTRIUM W7：补 redeem）。 */
const LEDGER_KINDS = WALLET_KINDS

async function load() {
    loading.value = true
    error.value = false
    try {
    const res = await platformAccountApi.allTransactions({
      page: page.value,
      pageSize: pageSize.value,
      kind: kind.value || undefined,
      q: query.value.trim() || undefined,
    })
    rows.value = res.transactions
    total.value = res.total
  }
  catch (e) {
    error.value = true
    notifyError(e)
  }
  finally {
    loading.value = false
    loadedOnce.value = true
  }
}

function onSearch() {
  page.value = 1
  void load()
}

// 搜索防抖(UNHEXBIUM W1:SearchInput 是逐键 v-model,与旧 `@change` 一次性触发等价化)
const searchDebounce = useTimeoutFn(onSearch, SEARCH_DEBOUNCE_MS)
watch(query, () => searchDebounce.start())

// 筛选/翻页即查;首挂由 onMounted 承担(Tab 懒挂载 = 首次进入才拉数据)。
watch([page, pageSize, kind], () => void load())
onMounted(load)
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle>
        {{ t('platformAccount.ledger') }}
      </CardTitle>
    </CardHeader>
    <CardContent class="flex flex-col gap-4 pt-6">
      <!-- UNHEXBIUM W1(令①):筛选行唯一容器 = FilterBar(旧形态 CardHeader 补 flex-row 反例) -->
      <FilterBar>
        <Select
          :model-value="kind === '' ? 'all' : kind"
          @update:model-value="(v: AcceptableValue) => (kind = v === 'all' ? '' : String(v))"
        >
          <SelectTrigger
            class="w-full sm:w-36"
            data-testid="platform-ledger-kind-filter"
            :aria-label="t('platformAccount.txnType')"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="all">{{ t('platformAccount.ledgerAllKinds') }}</SelectItem>
            <SelectItem v-for="k in LEDGER_KINDS" :key="k.value" :value="k.value">
              {{ t(k.labelKey) }}
            </SelectItem>
          </SelectContent>
        </Select>
        <SearchInput
          v-model="query"
          :placeholder="t('platformAccount.ledgerSearch')"
          testid="platform-ledger-search"
          width="w-full sm:w-48"
        />
      </FilterBar>
      <LoadingOverlay :active="loadedOnce && loading" />
      <div v-if="!loadedOnce" class="flex flex-col gap-2">
        <Skeleton v-for="i in 6" :key="i" class="h-10" />
      </div>
      <Empty v-else-if="error">
        <EmptyHeader>
          <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <Empty v-else-if="rows.length === 0">
        <EmptyHeader>
          <EmptyTitle>{{ t('platformAccount.emptyLedger') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <WalletTransactionsTable v-else :rows="rows" show-user caption="platform-wallet-ledger" />
      <PagerBar
        v-if="loadedOnce"
        class="mt-4"
        :page="page"
        :page-size="pageSize"
        :total="total"
        @update:page="(p: number) => (page = p)"
        @update:page-size="(s2: number) => (pageSize = s2)"
      />
    </CardContent>
  </Card>
</template>
