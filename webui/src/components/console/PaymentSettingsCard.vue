<script setup lang="ts">
/**
 * UNBIHEXIUM_V1 D3(业主令③「分类、整理和归纳系统设置」):**收款域**参数 ——
 * 支付开关(充值/提现各一枚)/ 订单 TTL / 充值界 / 出站超时 / 人民币固定折算率。
 *
 * WO-153 令③/④:落点自「商贸」页迁入**支付治理页**(`/console/payments` 设置分区);
 * 兑换码拆为独立一级条目,两者不再是同页 Tab。调用资金冻结(计费域)另迁
 * `BillingHoldCard`(设置页「推理」分区)—— 本卡不再承载非收款域键。
 *
 * 自装载自保存(GET `/api/v1/admin/settings` 快照回填 + bounds;开关 = 单键即时 PATCH、
 * 数值域 = 表单 PUT,失败受控回弹 —— 与设置页同一纪律);KV 键与 `settingsApi`
 * 零改动,零迁移。消费面 = `ConsolePaymentsPage`(设置分区)。
 */
import { onMounted, ref, type Ref } from 'vue'
import { SETTINGS_KEYS, settingsApi, type SettingsNumericKey } from '@/api'
import { useSettingsBounds, type NumericField } from '@/composables/useSettingsBounds'
import { NumberInput, SettingsSwitchRow } from '@/lib/components'
import { notifyError, notifySuccess } from '@/lib/notify'
import { rateMicrosOf, rateTextOf } from '@/lib/money'
import { t } from '@/locales'
import { SWITCH_GROUP } from '@/lib/cards'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

type SettingsSnapshot = Awaited<ReturnType<typeof settingsApi.updateSettings>>

const loading = ref(true)
const saving = ref(false)
const switchBusy = ref<string | null>(null)

const topupEnabled = ref(false)
const withdrawEnabled = ref(false)
const paymentOrderTtl = ref<number | undefined>(900)
const paymentMaxPending = ref<number | undefined>(1)
const paymentCreateRpm = ref<number | undefined>(10)
const paymentNotifyRpm = ref<number | undefined>(120)
const paymentDailyLimit = ref<number | undefined>(0)
const paymentTopupMin = ref<number | undefined>(5)
const paymentTopupMax = ref<number | undefined>(1000)
const paymentRequestTimeout = ref<number | undefined>(10)
/** 折算率编辑缓冲 = 十进制串(`7.15`);库内 micro 口径,换算唯一轨 = lib/money.ts */
const paymentRateText = ref('0')

const { numericInvalid, fieldsInvalid, inputMin, inputMax, applyBounds } = useSettingsBounds()

/** LANTHANUM_V1 D2 同式:数字输入首道约束 = 服务端 bounds 快照(HTML min/max) */
function numBounds(key: SettingsNumericKey): { min?: number, max?: number } {
  return { min: inputMin(key), max: inputMax(key) }
}

const PAYMENT_FIELDS: NumericField[] = [
  { value: paymentOrderTtl, key: SETTINGS_KEYS.paymentOrderTtlSecs },
  { value: paymentMaxPending, key: SETTINGS_KEYS.paymentMaxPendingOrders },
  { value: paymentCreateRpm, key: SETTINGS_KEYS.paymentCreateRpm },
  { value: paymentNotifyRpm, key: SETTINGS_KEYS.paymentNotifyRpm },
  { value: paymentDailyLimit, key: SETTINGS_KEYS.paymentDailyLimitUsd },
  { value: paymentTopupMin, key: SETTINGS_KEYS.paymentTopupMinUsd },
  { value: paymentTopupMax, key: SETTINGS_KEYS.paymentTopupMaxUsd },
  { value: paymentRequestTimeout, key: SETTINGS_KEYS.paymentRequestTimeoutSecs },
]

const PAYMENT_SWITCHES = [
  { key: SETTINGS_KEYS.topupEnabled, labelKey: 'consoleSettings.payment.topupEnabledLabel' },
  { key: SETTINGS_KEYS.withdrawEnabled, labelKey: 'consoleSettings.payment.withdrawEnabledLabel' },
] as const

const SWITCH_MODEL = {
  [SETTINGS_KEYS.topupEnabled]: topupEnabled,
  [SETTINGS_KEYS.withdrawEnabled]: withdrawEnabled,
} as const

function apply(s: SettingsSnapshot): void {
  topupEnabled.value = s.topup_enabled
  withdrawEnabled.value = s.withdraw_enabled
  paymentOrderTtl.value = s.payment_order_ttl_secs
  paymentMaxPending.value = s.payment_max_pending_orders
  paymentCreateRpm.value = s.payment_create_rpm
  paymentNotifyRpm.value = s.payment_notify_rpm
  paymentDailyLimit.value = s.payment_daily_limit_usd
  paymentTopupMin.value = s.payment_topup_min_usd
  paymentTopupMax.value = s.payment_topup_max_usd
  paymentRequestTimeout.value = s.payment_request_timeout_secs
  paymentRateText.value = rateTextOf(s.payment_cny_per_usd_micros)
  applyBounds(s.bounds)
}

onMounted(async () => {
  try {
    apply(await settingsApi.settings())
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
})

/** 单键即时 PATCH(失败回弹;SUMMIT_V1 D3 同范式) */
async function toggleSwitch(key: string, next: boolean): Promise<void> {
  if (switchBusy.value) return
  switchBusy.value = key
  try {
    apply(await settingsApi.updateSettings({ [key]: next }))
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    switchBusy.value = null
  }
}

function paymentInvalid(): boolean {
  // 与设置页原判据同式:数值域本地预校验 + 折算率 micro 域 bounds 判(NM-35)
  return fieldsInvalid(PAYMENT_FIELDS)
    || numericInvalid(rateMicrosOf(paymentRateText.value), SETTINGS_KEYS.paymentCnyPerUsdMicros)
}

async function savePayment(): Promise<void> {
  if (paymentInvalid()) return
  saving.value = true
  try {
    apply(await settingsApi.updateSettings({
      payment_order_ttl_secs: paymentOrderTtl.value!,
      payment_max_pending_orders: paymentMaxPending.value!,
      payment_create_rpm: paymentCreateRpm.value!,
      payment_notify_rpm: paymentNotifyRpm.value!,
      payment_daily_limit_usd: paymentDailyLimit.value!,
      payment_topup_min_usd: paymentTopupMin.value!,
      payment_topup_max_usd: paymentTopupMax.value!,
      payment_request_timeout_secs: paymentRequestTimeout.value!,
      payment_cny_per_usd_micros: rateMicrosOf(paymentRateText.value)!,
    }))
    notifySuccess('consoleSettings.payment.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

function switchRef(key: string): Ref<boolean> {
  return SWITCH_MODEL[key as keyof typeof SWITCH_MODEL]
}
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle>{{ t('consoleSettings.payment.title') }}</CardTitle>
      <CardDescription>{{ t('consoleSettings.payment.intro') }}</CardDescription>
    </CardHeader>
    <CardContent>
      <Skeleton
        v-if="loading"
        class="h-24"
      />
      <form
        v-else
        novalidate
        @submit.prevent="savePayment"
      >
        <FieldGroup>
          <div :class="SWITCH_GROUP">
            <SettingsSwitchRow
              v-for="sw in PAYMENT_SWITCHES"
              :key="sw.key"
              :label="t(sw.labelKey)"
              :checked="switchRef(sw.key).value"
              :disabled="switchBusy === sw.key"
              @update:checked="(v: boolean) => toggleSwitch(sw.key, v)"
            />
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <Field>
              <FieldLabel for="payment-order-ttl">{{ t('consoleSettings.payment.orderTtl') }}</FieldLabel>
              <NumberInput
                v-model="paymentOrderTtl"
                v-bind="numBounds(SETTINGS_KEYS.paymentOrderTtlSecs)"
                id="payment-order-ttl"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-max-pending">{{ t('consoleSettings.payment.maxPendingLabel') }}</FieldLabel>
              <NumberInput
                v-model="paymentMaxPending"
                v-bind="numBounds(SETTINGS_KEYS.paymentMaxPendingOrders)"
                id="payment-max-pending"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-create-rpm">{{ t('consoleSettings.payment.createRpmLabel') }}</FieldLabel>
              <NumberInput
                v-model="paymentCreateRpm"
                v-bind="numBounds(SETTINGS_KEYS.paymentCreateRpm)"
                id="payment-create-rpm"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-notify-rpm">{{ t('consoleSettings.payment.notifyRpmLabel') }}</FieldLabel>
              <NumberInput
                v-model="paymentNotifyRpm"
                v-bind="numBounds(SETTINGS_KEYS.paymentNotifyRpm)"
                id="payment-notify-rpm"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-daily-limit">{{ t('consoleSettings.payment.dailyLimitLabel') }}</FieldLabel>
              <NumberInput
                v-model="paymentDailyLimit"
                v-bind="numBounds(SETTINGS_KEYS.paymentDailyLimitUsd)"
                id="payment-daily-limit"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-topup-min">{{ t('consoleSettings.payment.topupMin') }}</FieldLabel>
              <NumberInput
                v-model="paymentTopupMin"
                v-bind="numBounds(SETTINGS_KEYS.paymentTopupMinUsd)"
                id="payment-topup-min"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-topup-max">{{ t('consoleSettings.payment.topupMax') }}</FieldLabel>
              <NumberInput
                v-model="paymentTopupMax"
                v-bind="numBounds(SETTINGS_KEYS.paymentTopupMaxUsd)"
                id="payment-topup-max"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-request-timeout">{{ t('consoleSettings.payment.requestTimeout') }}</FieldLabel>
              <NumberInput
                v-model="paymentRequestTimeout"
                v-bind="numBounds(SETTINGS_KEYS.paymentRequestTimeoutSecs)"
                id="payment-request-timeout"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <Field>
              <FieldLabel for="payment-cny-rate">{{ t('consoleSettings.payment.rateLabel') }}</FieldLabel>
              <Input
                id="payment-cny-rate"
                v-model="paymentRateText"
                class="max-w-32 tabular-nums"
                inputmode="decimal"
                autocomplete="off"
              />
            </Field>
          </div>
          <div>
            <Button
              type="submit"
              :disabled="saving || paymentInvalid()"
            >
              {{ t('consoleSettings.save') }}
            </Button>
          </div>
        </FieldGroup>
      </form>
    </CardContent>
  </Card>
</template>
