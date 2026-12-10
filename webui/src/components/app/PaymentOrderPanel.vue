<script setup lang="ts">
/**
 * 当前支付单面板（UNHEXTRIUM W4；第一百六十次业主令⑥）。
 *
 * 支付职能唯一宿主 = 收银台：状态轮询、二维码出码（`QrCode` 单源）、整页跳 PSP、
 * 取消/刷新/返回。出码单源 = `components/app/QrCode.vue`（TL-09a2）。
 * 独立「支付结果」页已退役；`/payments/:topupNo` 仅作 PSP
 * 同步回跳的兼容 redirect。面板只按 **prop 单号**拉单，不读地址栏其它参数
 * （V-018：回跳参数一律不信任，资金真值 = 服务端状态）。
 */
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { CircleCheck, CircleX, Inbox } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { paymentApi } from '@/api'
import type { PaymentTopupDto } from '@/api'
import { notifyError, notifySuccess, notifyWarn } from '@/lib/notify'
import { useSessionStore } from '@/stores/session'
import { t, type MessageKey } from '@/locales'
import { pspRedirectOf } from '@/lib/domain/payment'
import { formatDateTime } from '@/lib/format'
import { formatNumber, formatUsd } from '@/lib/money'
import { useCountdown } from '@/composables/useCountdown'
import { KvRow, LoadingOverlay, QrCode } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'

const props = defineProps<{ topupNo: string }>()
const emit = defineEmits<{ changed: [] }>()

const router = useRouter()
const session = useSessionStore()

const topup = ref<PaymentTopupDto | null>(null)
// WO-166 令④:首帧即骨架(禁 loading=false 首帧走空/错态)
const loading = ref(true)
const loadedOnce = ref(false)
const PENDING_STATES = new Set(['pending', 'paid'])
let settledNotified = ''

function statusLabel(status: PaymentTopupDto['status']): string {
  return t(`payment.status.${status}` as MessageKey)
}

async function load(quiet = false) {
  loading.value = true
  try {
    const row = await paymentApi.order(props.topupNo)
    topup.value = row
    // settled 落袋：余额回写会话快照；成功吐司同一单只发一次
    if (row.status === 'settled' && settledNotified !== row.topup_no) {
      settledNotified = row.topup_no
      if (!quiet) notifySuccess('payment.settledToast', { amount: formatUsd(row.amount_usd) })
      void session.fetchMe().catch(() => notifyWarn('common.meRefreshFail'))
    }
  }
  catch (e) {
    if (!quiet) notifyError(e)
  }
  finally {
    loading.value = false
    loadedOnce.value = true
  }
}

// 轮询 = useCountdown 单例；归零重启（旧结果页只跑一次的缺陷在此根修）
const tick = ref(2)
const countdown = useCountdown(tick)
watch(tick, (v) => {
  if (v <= 0) {
    if (topup.value && PENDING_STATES.has(topup.value.status)) {
      tick.value = 2
      countdown.start()
      void load(true)
    }
    else {
      countdown.stop()
    }
  }
})

watch(() => props.topupNo, (no) => {
  countdown.stop()
  topup.value = null
  loadedOnce.value = false
  settledNotified = ''
  if (no) {
    tick.value = 2
    countdown.start()
    void load()
  }
}, { immediate: true })

function goCheckout() {
  const url = topup.value ? pspRedirectOf(topup.value) : null
  if (url) window.location.assign(url)
}

function goWallet() {
  void router.push('/wallet')
}

const cancelBusy = ref(false)
async function cancelOrder() {
  if (!topup.value || cancelBusy.value) return
  cancelBusy.value = true
  try {
    topup.value = await paymentApi.cancelOrder(topup.value.topup_no)
    notifySuccess('payment.cancelSuccess', { no: topup.value.topup_no })
    emit('changed')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    cancelBusy.value = false
  }
}

const title = computed(() => t('payment.currentOrderTitle'))
</script>

<template>
  <Card
    data-testid="checkout-current-order"
    class="relative"
  >
    <CardHeader>
      <CardTitle>{{ title }}</CardTitle>
      <CardDescription>{{ topupNo }}</CardDescription>
    </CardHeader>
    <CardContent>
      <Skeleton v-if="!loadedOnce && loading" class="h-24" />
      <Empty v-else-if="!topup">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="Inbox" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('payment.orderNotFound') }}</EmptyTitle>
        </EmptyHeader>
        <EmptyContent>
          <Button
            variant="outline"
            size="sm"
            data-testid="payment-order-back"
            @click="goWallet"
          >
            {{ t('payment.backWallet') }}
          </Button>
        </EmptyContent>
      </Empty>
      <template v-else>
        <div class="mb-4 flex items-center gap-2">
          <MorphIcon
            v-if="topup.status === 'settled'"
            :icon="CircleCheck"
            reducedMotion="user"
            class="size-5 text-success-foreground"
          />
          <MorphIcon
            v-else-if="topup.status === 'expired' || topup.status === 'canceled' || topup.status === 'failed'"
            :icon="CircleX"
            reducedMotion="user"
            class="size-5 text-warning-foreground"
          />
          <Badge
            variant="outline"
            data-testid="payment-order-status"
          >
            {{ statusLabel(topup.status) }}
          </Badge>
          <span
            v-if="topup.failure_code"
            class="text-xs text-warning-foreground"
          >
            {{ t('payment.fulfillFailed') }}
          </span>
        </div>
        <div
          v-if="topup.checkout_kind === 'qrcode'"
          class="mb-4 flex flex-col items-center gap-2"
        >
          <QrCode
            :value="topup.checkout_url ?? ''"
            :alt="t('payment.qrAlt')"
            :size="180"
            class="size-45 rounded-md border"
            data-testid="payment-order-qr"
            @error="notifyError"
          />
          <p class="text-xs text-muted-foreground">
          </p>
        </div>
        <div class="flex flex-col">
          <KvRow :label="t('payment.colAmount')">
            {{ formatUsd(topup.amount_usd) }}
          </KvRow>
          <KvRow
            v-if="topup.currency === 'cny'"
            :label="t('payment.colProviderAmount')"
          >
            {{ formatNumber(topup.provider_amount) }}
          </KvRow>
          <KvRow
            v-if="topup.fx_rate"
            :label="t('payment.colFxRate')"
          >
            {{ formatNumber(topup.fx_rate) }}
          </KvRow>
          <KvRow :label="t('payment.colExpires')">
            {{ formatDateTime(topup.expires_at) }}
          </KvRow>
          <KvRow
            v-if="topup.paid_at"
            :label="t('payment.colPaidAt')"
          >
            {{ formatDateTime(topup.paid_at) }}
          </KvRow>
          <KvRow
            v-if="topup.settled_at"
            :label="t('payment.colSettledAt')"
          >
            {{ formatDateTime(topup.settled_at) }}
          </KvRow>
        </div>
        <div class="mt-4 flex gap-2">
          <Button
            v-if="pspRedirectOf(topup)"
            size="sm"
            data-testid="payment-order-checkout"
            @click="goCheckout"
          >
            {{ t('payment.goCheckout') }}
          </Button>
          <Button
            v-if="topup.status === 'pending'"
            variant="outline"
            size="sm"
            :disabled="cancelBusy"
            data-testid="payment-order-cancel"
            @click="cancelOrder"
          >
            {{ t('payment.cancelOrderAction') }}
          </Button>
          <Button
            v-if="PENDING_STATES.has(topup.status)"
            variant="outline"
            size="sm"
            data-testid="payment-order-refresh"
            @click="load()"
          >
            {{ t('payment.refresh') }}
          </Button>
          <Button
            size="sm"
            data-testid="payment-order-back"
            @click="goWallet"
          >
            {{ t('payment.backWallet') }}
          </Button>
        </div>
      </template>
      <LoadingOverlay :active="loadedOnce && loading" />
    </CardContent>
  </Card>
</template>
