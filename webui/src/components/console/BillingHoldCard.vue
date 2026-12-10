<script setup lang="ts">
/**
 * WO-153 令③/④(业主:功能应各归其域):**调用资金冻结**是计费域策略
 * (推理准入的可用额口径),不是支付域参数 —— 自「支付参数卡」迁出到
 * 设置页「推理」分区自持一卡。
 *
 * 与 `PaymentSettingsCard` 同一纪律:自装载自保存(GET 快照回填 + bounds;
 * 开关 = 单键即时 PATCH、TTL = 表单 PUT,失败受控回弹);KV 键零改动。
 */
import { onMounted, ref } from 'vue'
import { SETTINGS_KEYS, settingsApi } from '@/api'
import { useSettingsBounds } from '@/composables/useSettingsBounds'
import { NumberInput, SettingsSwitchRow } from '@/lib/components'
import { notifyError, notifySuccess } from '@/lib/notify'
import { t } from '@/locales'
import { SWITCH_GROUP, CARD_W } from '@/lib/cards'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

const loading = ref(true)
const saving = ref(false)
const switchBusy = ref(false)

const holdEnabled = ref(true)
const holdTtl = ref<number | undefined>(900)

const { numericInvalid, inputMin, inputMax, applyBounds } = useSettingsBounds()

function apply(s: Awaited<ReturnType<typeof settingsApi.settings>>): void {
  holdEnabled.value = s.wallet_hold_enabled
  holdTtl.value = s.wallet_hold_ttl_secs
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

async function toggle(next: boolean): Promise<void> {
  if (switchBusy.value) return
  switchBusy.value = true
  try {
    apply(await settingsApi.updateSettings({ [SETTINGS_KEYS.walletHoldEnabled]: next }))
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    switchBusy.value = false
  }
}

async function save(): Promise<void> {
  if (numericInvalid(holdTtl.value!, SETTINGS_KEYS.walletHoldTtlSecs)) return
  saving.value = true
  try {
    apply(await settingsApi.updateSettings({ wallet_hold_ttl_secs: holdTtl.value! }))
    notifySuccess('consoleSettings.payment.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

function ttlBounds(): { min?: number, max?: number } {
  return { min: inputMin(SETTINGS_KEYS.walletHoldTtlSecs), max: inputMax(SETTINGS_KEYS.walletHoldTtlSecs) }
}
</script>

<template>
  <Card :class="CARD_W.settings">
    <CardHeader>
      <CardTitle>{{ t('consoleSettings.billingHold.title') }}</CardTitle>
      <CardDescription>{{ t('consoleSettings.billingHold.description') }}</CardDescription>
    </CardHeader>
    <CardContent>
      <Skeleton
        v-if="loading"
        class="h-20"
      />
      <form
        v-else
        novalidate
        @submit.prevent="save"
      >
        <FieldGroup>
          <div :class="SWITCH_GROUP">
            <SettingsSwitchRow
              :label="t('consoleSettings.payment.holdEnabledLabel')"
              :checked="holdEnabled"
              :disabled="switchBusy"
              @update:checked="toggle"
            />
          </div>
          <Field>
            <FieldLabel for="billing-hold-ttl">{{ t('consoleSettings.payment.holdTtlLabel') }}</FieldLabel>
            <NumberInput
              v-model="holdTtl"
              v-bind="ttlBounds()"
              id="billing-hold-ttl"
              class="max-w-32 tabular-nums"
            />
          </Field>
          <div>
            <Button
              type="submit"
              :disabled="saving"
            >
              {{ t('consoleSettings.save') }}
            </Button>
          </div>
        </FieldGroup>
      </form>
    </CardContent>
  </Card>
</template>
