<script setup lang="ts">
/**
 * 收银台(SAMARIUM_V1 D3,第六十次业主要求③「订阅和支付不要共同放在一个界面,
 * 两个完全不同的领域各自独立界面」)。
 *
 * 支付域唯一用户面入口:`/checkout`(query 语义单源 `lib/checkout.ts` 解析):
 * 充值腿:`/checkout?amount=<usd>`(钱包「充值」跳入;金额=意图,服务端 clamp)。
 * FERRUM_V1 D5:订阅直购腿随订阅域物理退役(后端拒绝非 topup 意图)。
 *
 * 下单成功 → 载体分派(qrcode 留站内跳结果页出码 / redirect 整页跳 PSP);
 * 失败 → toast + 停留本页可重试。本页**只属支付域**:不消费 plansApi、不展示
 * 订阅权益语义(域分离不变量 V-SM-02 由宪审臂钉死)。
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { ApiError, paymentApi } from '@/api'
import type { PaymentProviderDto, PaymentTopupDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { notifyErrorText, notifyFromApiError } from '@/lib/notify'
import { pspRedirectOf } from '@/lib/domain/payment'
import { parseCheckoutIntent, type CheckoutIntent } from '@/lib/domain/checkout'
import { formatUsd } from '@/lib/money'
import { newIdempotencyKey } from '@/lib/idempotency'
import { PageHeader, PaymentOrderPanel, PaymentOrdersCard } from '@/lib/components'
import { KvRow } from '@/lib/components'
import { NumberInput } from '@/lib/components'
import { LoadingOverlay } from '@/lib/components'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'

const route = useRoute()
const router = useRouter()

/** 意图一次解析(进入即定型;刷新 = 同意图重入,符合收银台幂等语义) */
const intent = computed<CheckoutIntent | null>(() => parseCheckoutIntent(route.query))

/** 当前支付单(继续支付/下单后 qrcode 出码):只作服务端拉单身份 */
const currentNo = computed(() => (typeof route.query.topup === 'string' ? route.query.topup : ''))
const ordersKey = ref(0)

const providersHandle = useAsyncData((signal) => paymentApi.providers(signal))
const providers = computed<PaymentProviderDto[]>(() => providersHandle.data.value ?? [])
const providerId = ref<number | undefined>(undefined)
onMounted(() => {
  void providersHandle.run().then(() => {
    providerId.value = providers.value[0]?.id
  })
})

const amount = ref<number | undefined>(intent.value?.amountUsd)
const busy = ref(false)

/** 通道bounds(充值腿 clamp 提示;服务端是权威,客户端只做防呆) */
const bounds = computed(() => {
  const p = providers.value.find(x => x.id === providerId.value)
  return { min: p?.topup_min_usd ?? 0, max: p?.topup_max_usd ?? 0 }
})

async function placeOrder() {
  const it = intent.value
  if (!it || providerId.value === undefined || busy.value) return
  if (!amount.value) return
  const { min, max } = bounds.value
  if (amount.value < min || amount.value > max) {
    notifyErrorText(t('payment.boundsMessage', { min: formatUsd(min), max: formatUsd(max) }))
    return
  }
  busy.value = true
  try {
    const topup: PaymentTopupDto = await paymentApi.createOrder(
      { provider_id: providerId.value, purpose: 'topup', amount_usd: amount.value },
      newIdempotencyKey(),
    )
    // 载体去向判据单源:redirect 整页跳 PSP;qrcode 留在收银台出码(面板)
    const psp = pspRedirectOf(topup)
    if (psp) window.location.assign(psp)
    else await router.replace({ path: '/checkout', query: { ...route.query, topup: topup.topup_no } })
  }
  catch (e) {
    notifyFromApiError(e)
    // WO-156 令①:在途上限命中 ⇒ 引导去钱包处理现存支付单(续付/取消)
    if (e instanceof ApiError && e.code === 'payment_order_limit_reached') {
      void router.push('/wallet')
    }
  }
  finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('checkout.title')"
    />

    <Card>
      <CardHeader>
        <CardTitle>
          {{ t('checkout.intentTitle') }}
        </CardTitle>
      </CardHeader>
      <CardContent class="relative">
        <!-- 意图缺失(直开无参):中性空态,不猜语义 -->
        <Empty
          v-if="!intent"
          class="py-8"
          data-testid="checkout-no-intent"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('checkout.noIntent') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button
              variant="outline"
              size="sm"
              @click="() => router.push('/wallet')"
            >
              {{ t('checkout.backWallet') }}
            </Button>
          </EmptyContent>
        </Empty>
        <template v-else>
          <div class="flex flex-col gap-3 text-sm">
            <KvRow :label="t('checkout.intent')">
              <span class="font-medium">{{ t('checkout.intentTopup') }}</span>
            </KvRow>
            <div class="flex flex-wrap items-center gap-2">
              <FieldLabel for="checkout-amount" class="text-xs text-muted-foreground">{{ t('payment.colAmount') }}</FieldLabel>
              <NumberInput
                id="checkout-amount"
                v-model="amount"
                :min="bounds.min"
                :max="bounds.max"
                :step="0.01"
                class="w-40 tabular-nums"
              />
              <span
                v-if="providerId !== undefined"
                class="text-xs text-muted-foreground"
              >
                {{ t('payment.boundsMessage', { min: formatUsd(bounds.min), max: formatUsd(bounds.max) }) }}
              </span>
            </div>
          </div>

          <div class="mt-4 flex flex-col gap-3 border-t pt-4">
            <Empty
              v-if="providersHandle.phase.value === 'empty'"
              class="py-4"
              data-testid="checkout-no-providers"
            >
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <MorphIcon :icon="Inbox" reducedMotion="user" />
                </EmptyMedia>
                <EmptyTitle>{{ t('payment.notOffered') }}</EmptyTitle>
              </EmptyHeader>
            </Empty>
            <Skeleton
              v-else-if="providersHandle.phase.value === 'loading'"
              class="h-9 w-64 max-w-full"
            />
            <template v-else>
              <div class="flex flex-wrap items-center gap-2">
                <FieldLabel for="checkout-provider" class="text-xs text-muted-foreground">{{ t('payment.providerLabel') }}</FieldLabel>
                <Select
                  :model-value="providerId"
                  @update:model-value="(v: unknown) => (providerId = Number(v))"
                >
                  <SelectTrigger
                    id="checkout-provider"
                    class="w-56"
                    data-testid="checkout-provider"
                  >
                    <SelectValue :placeholder="t('payment.providerLabel')" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem
                      v-for="p in providers"
                      :key="p.id"
                      :value="p.id"
                    >
                      {{ p.name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div>
                <Button
                  data-testid="checkout-submit"
                  :disabled="busy || providerId === undefined || !amount"
                  @click="placeOrder"
                >
                  {{ t('checkout.placeOrder') }}
                </Button>
              </div>
            </template>
          </div>
        </template>
        <LoadingOverlay :active="busy" />
      </CardContent>
    </Card>

    <!-- UNHEXTRIUM W4(令⑥):支付单面板收银台内联(二维码/轮询/取消/跳 PSP);
         支付单卡在变更后重挂载刷新 -->
    <PaymentOrderPanel
      v-if="currentNo"
      :key="currentNo"
      :topup-no="currentNo"
      @changed="ordersKey++"
    />

    <!-- UNHEXBIUM W2(令②):支付单板块自钱包页迁此(充值意图卡下方) -->
    <PaymentOrdersCard :key="ordersKey" />
  </div>
</template>
