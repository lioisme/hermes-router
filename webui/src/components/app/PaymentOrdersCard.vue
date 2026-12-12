<script setup lang="ts">
/**
 * 支付单卡（UNHEXTRIUM W3；第一百六十次业主令③）：
 * 待支付与历史合并为**一张标准表格**——状态筛选 + 全站唯一 `PagerBar` + 全局页宽偏好。
 * 旧形态（固定 5 条/页、单档页宽隐藏、单页整条隐藏、待付固定 10 条无分页）已退役。
 * 数据面 = 服务端 `GET /payment/orders`（status 逗号集合 / page / page_size / total）。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { paymentApi, type PaymentOrderListItemDto } from '@/api'
import { t, type MessageKey } from '@/locales'
import { formatUsd } from '@/lib/money'
import { formatDateTime } from '@/lib/format'
import { remainingLabel } from '@/lib/domain/payment'
import { notifyError, notifySuccess } from '@/lib/notify'
import { useCountdown } from '@/composables/useCountdown'
import { FilterBar, LoadingOverlay, PagerBar, StackTable, TablePanelSkeleton, TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { useUiStore } from '@/stores/ui'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'

/** 历史单 = 终态集合；与 pending 互斥（同一判定源，总分行数一致）。 */
const HISTORY_STATUSES = 'paid,settled,expired,canceled,failed'

const router = useRouter()
const ui = useUiStore()

const orders = ref<PaymentOrderListItemDto[]>([])
const ordersTotal = ref(0)
const page = ref(1)
const statusFilter = ref<'all' | 'pending' | 'history'>('all')
// WO-166 令④:首帧即骨架(禁 loading=false 首帧走空/错态)
const loading = ref(true)
const loadedOnce = ref(false)
const nowMs = ref(Date.now())
const pageSize = computed({
  get: () => ui.listPageSize,
  set: (v: number) => { ui.listPageSize = v },
})

/** 1Hz tick 仍走 useCountdown 单例（页面禁自持计时器）。 */
const tick = ref(1)
const countdown = useCountdown(tick)
watch(tick, (v) => {
  nowMs.value = Date.now()
  if (v <= 0) {
    tick.value = 1
    countdown.start()
  }
})
countdown.start()

const statusQuery = computed(() => {
  if (statusFilter.value === 'pending') return 'pending'
  if (statusFilter.value === 'history') return HISTORY_STATUSES
  return undefined
})

async function loadOrders() {
  loading.value = true
  try {
    const res = await paymentApi.orders({ status: statusQuery.value, page: page.value, page_size: pageSize.value })
    orders.value = res.orders
    ordersTotal.value = res.total
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
    loadedOnce.value = true
  }
}

function statusLabel(status: PaymentOrderListItemDto['status']): string {
  return t(`payment.status.${status}` as MessageKey)
}

function remainingOf(order: PaymentOrderListItemDto): string {
  return remainingLabel(order.expires_at, nowMs.value)
}

function resumeOrder(order: PaymentOrderListItemDto) {
  void router.push({ path: '/checkout', query: { topup: order.topup_no } })
}

async function cancelOrder(topupNo: string) {
  try {
    await paymentApi.cancelOrder(topupNo)
    notifySuccess('payment.cancelSuccess', { no: topupNo })
    await loadOrders()
  }
  catch (e) {
    notifyError(e)
  }
}

watch(statusFilter, () => {
  page.value = 1
  void loadOrders()
})
// 全局页宽偏好随动（设置页改动即时生效；PagerBar 只写偏好，不另发请求）
watch(pageSize, () => {
  page.value = 1
  void loadOrders()
})
onMounted(() => void loadOrders())
</script>

<template>
  <Card data-testid="payment-orders-card">
    <CardHeader>
      <CardTitle>
        {{ t('payment.ordersTitle') }}
      </CardTitle>
    </CardHeader>
    <CardContent class="relative flex flex-col gap-4">
      <FilterBar>
        <Select
          :model-value="statusFilter"
          @update:model-value="(v: unknown) => (statusFilter = v as typeof statusFilter)"
        >
          <SelectTrigger class="w-full sm:w-44" data-testid="payment-status-filter" :aria-label="t('payment.statusFilter')">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="all">
              {{ t('common.all') }}
            </SelectItem>
            <SelectItem value="pending">
              {{ t('payment.status.pending') }}
            </SelectItem>
            <SelectItem value="history">
              {{ t('payment.historyTitle') }}
            </SelectItem>
          </SelectContent>
        </Select>
      </FilterBar>

      <TablePanelSkeleton
        v-if="!loadedOnce && loading"
        bare
        :gap="4"
        :rows="pageSize"
        :toolbar="true"
      />
      <Empty v-else-if="!orders.length">
        <EmptyHeader>
          <EmptyTitle>{{ t('payment.myOrdersEmpty') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <template v-else>
        <StackTable :caption="t('payment.ordersTitle')">
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('payment.colOrderNo') }}</TableHead>
              <TableHead :class="COL.num.cls" data-col-display="metric">{{ t('payment.colAmount') }}</TableHead>
              <TableHead :class="COL.text.cls" data-col-display="metric" data-col-priority="secondary">{{ t('payment.colProvider') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('payment.colStatus') }}</TableHead>
              <TableHead :class="COL.datetime.cls" data-col-display="metric-wide" data-col-priority="secondary">{{ t('payment.colExpires') }}</TableHead>
              <TableHead :class="COL.action.cls" />
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow v-for="o in orders" :key="o.topup_no" data-testid="wallet-order-row">
              <TableCell :class="[COL.name.cls, 'font-mono']">
                <TruncatedText :text="o.topup_no" />
              </TableCell>
              <TableCell :class="`${COL.num.cls} font-mono`">
                {{ formatUsd(o.amount_usd) }}
              </TableCell>
              <TableCell :class="COL.text.cls">
                <TruncatedText :text="o.provider_name || t('payment.providerArchived')" />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <Badge :variant="o.status === 'pending' ? 'default' : 'outline'">
                  {{ statusLabel(o.status) }}
                </Badge>
                <span
                  v-if="o.status === 'pending'"
                  class="ml-2 text-xs text-muted-foreground"
                >{{ remainingOf(o) }}</span>
              </TableCell>
              <TableCell :class="COL.datetime.cls">
                {{ formatDateTime(o.expires_at) }}
              </TableCell>
              <TableCell :class="COL.action.cls">
                <template v-if="o.status === 'pending'">
                  <Button
                    variant="outline"
                    size="sm"
                    data-testid="wallet-order-resume"
                    @click="resumeOrder(o)"
                  >
                    {{ t('payment.resumeAction') }}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="wallet-order-cancel"
                    @click="cancelOrder(o.topup_no)"
                  >
                    {{ t('payment.cancelOrderAction') }}
                  </Button>
                </template>
                <span v-else class="text-muted-foreground">—</span>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar
          :page="page"
          :page-size="pageSize"
          :total="ordersTotal"
          @update:page="(p: number) => { page = p; void loadOrders() }"
          @update:page-size="(s: number) => { pageSize = s }"
        />
      </template>
      <LoadingOverlay :active="loadedOnce && loading" />
    </CardContent>
  </Card>
</template>
