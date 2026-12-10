<script setup lang="ts">
/**
 * UNBIHEXIUM_V1 D3(业主令③「分类、整理和归纳系统设置」):邮件能力开关 +
 * 邮箱准入策略 —— 自系统设置 mail 分区迁入**邮件中心**(功能域归类;业主例示
 * 「系统设置界面的邮件就应当迁移到邮件界面」)。
 *
 * 自装载自保存(GET `/api/v1/admin/settings` 快照回填;开关 = 单键即时 PATCH、策略 =
 * 表单 PUT,失败受控回弹 —— 与设置页同一纪律);KV 键与 `settingsApi` 零改动,
 * 零迁移。消费面 = `MailCenterPage` 新 `policy` 页签。
 */
import { onMounted, ref } from 'vue'
import { SETTINGS_KEYS, settingsApi } from '@/api'
import { SettingsSwitchRow } from '@/lib/components'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { t } from '@/locales'
import { SWITCH_GROUP } from '@/lib/cards'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'

type SettingsSnapshot = Awaited<ReturnType<typeof settingsApi.updateSettings>>

const loading = ref(true)
const emailEnabled = ref(true)
const emailVerificationEnabled = ref(true)
const emailDomainPolicy = ref<'off' | 'whitelist' | 'blacklist'>('off')
const emailWhitelistText = ref('')
const emailBlacklistText = ref('')
const emailBlockDisposable = ref(true)
const emailRejectAliases = ref(false)
const policySaving = ref(false)
const switchBusy = ref<string | null>(null)

function apply(s: SettingsSnapshot): void {
  emailEnabled.value = s.email_enabled
  emailVerificationEnabled.value = s.email_verification_enabled
  emailDomainPolicy.value = s.email_domain_policy
  emailWhitelistText.value = s.email_domain_whitelist
  emailBlacklistText.value = s.email_domain_blacklist
  emailBlockDisposable.value = s.email_block_disposable
  emailRejectAliases.value = s.email_reject_aliases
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

/** 单键即时 PATCH(失败回弹;AURORA_V1 D2 / SUMMIT_V1 D3 同范式) */
async function toggleSetting(key: string, next: boolean): Promise<void> {
  if (switchBusy.value) return
  // 互锁前端提示(权威校验在后端):开验证须邮箱能力开启(原设置页 toggleSwitch 同律)
  if (key === SETTINGS_KEYS.emailVerificationEnabled && next && !emailEnabled.value) {
    notifyErrorText(t('consoleSettings.emailVerificationRequiresEmail'))
    return
  }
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

async function savePolicy(): Promise<void> {
  policySaving.value = true
  try {
    // 两布尔开关已拆为即时 PATCH;本保存只管策略档位与白/黑名单文本域
    apply(await settingsApi.updateSettings({
      email_domain_policy: emailDomainPolicy.value,
      email_domain_whitelist: emailWhitelistText.value.trim(),
      email_domain_blacklist: emailBlacklistText.value.trim(),
    }))
    notifySuccess('consoleSettings.emailPolicy.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    policySaving.value = false
  }
}

const MAIL_SWITCHES = [
  { key: SETTINGS_KEYS.emailEnabled, labelKey: 'consoleSettings.emailLabel' },
  { key: SETTINGS_KEYS.emailVerificationEnabled, labelKey: 'consoleSettings.emailVerificationLabel' },
] as const
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- AURORA_V1 D2:邮件能力开关(原设置页 mail 分区第一卡) -->
    <Card>
      <CardContent>
        <Skeleton
          v-if="loading"
          class="h-24"
        />
        <div
          v-else
          :class="SWITCH_GROUP"
        >
          <SettingsSwitchRow
            v-for="sw in MAIL_SWITCHES"
            :key="sw.key"
            :label="t(sw.labelKey)"
            :checked="sw.key === SETTINGS_KEYS.emailEnabled ? emailEnabled : emailVerificationEnabled"
            :disabled="switchBusy === sw.key || loading"
            @update:checked="(v: boolean) => toggleSetting(sw.key, v)"
          />
        </div>
      </CardContent>
    </Card>

    <!-- MERIDIAN_V1 D8:邮箱准入(域名白/黑名单 + 一次性域名拦截 + 别名拒绝) -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('consoleSettings.emailPolicy.title') }}</CardTitle>
        <CardDescription>{{ t('consoleSettings.emailPolicy.intro') }}</CardDescription>
      </CardHeader>
      <CardContent>
        <form
          novalidate
          autocomplete="off"
          @submit.prevent="savePolicy"
        >
          <FieldGroup>
            <Field>
              <FieldLabel for="email-domain-policy">{{ t('consoleSettings.emailPolicy.policy') }}</FieldLabel>
              <Select
                v-model="emailDomainPolicy"
                :disabled="loading"
              >
                <SelectTrigger id="email-domain-policy">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="off">
                    {{ t('consoleSettings.emailPolicy.policyOff') }}
                  </SelectItem>
                  <SelectItem value="whitelist">
                    {{ t('consoleSettings.emailPolicy.policyWhitelist') }}
                  </SelectItem>
                  <SelectItem value="blacklist">
                    {{ t('consoleSettings.emailPolicy.policyBlacklist') }}
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="email-whitelist">{{ t('consoleSettings.emailPolicy.whitelist') }}</FieldLabel>
              <Textarea
                id="email-whitelist"
                v-model="emailWhitelistText"
                :placeholder="t('consoleSettings.emailPolicy.listPlaceholder')"
              />
            </Field>
            <Field>
              <FieldLabel for="email-blacklist">{{ t('consoleSettings.emailPolicy.blacklist') }}</FieldLabel>
              <Textarea
                id="email-blacklist"
                v-model="emailBlacklistText"
                :placeholder="t('consoleSettings.emailPolicy.listPlaceholder')"
              />
            </Field>
            <!-- PALLADIUM D5(V80):与密码复杂度四旗同改 —— 盒装行统一为 `SettingsSwitchRow` -->
            <div :class="SWITCH_GROUP">
              <SettingsSwitchRow
                for-id="email-block-disposable"
                :label="t('consoleSettings.emailPolicy.blockDisposable')"
                :checked="emailBlockDisposable"
                :disabled="switchBusy !== null"
                @update:checked="(v: boolean) => toggleSetting('email_block_disposable', v)"
              />
              <SettingsSwitchRow
                for-id="email-reject-aliases"
                :label="t('consoleSettings.emailPolicy.rejectAliases')"
                :checked="emailRejectAliases"
                :disabled="switchBusy !== null"
                @update:checked="(v: boolean) => toggleSetting('email_reject_aliases', v)"
              />
            </div>
            <div>
              <Button
                type="submit"
                :disabled="policySaving || loading"
              >
                {{ t('consoleSettings.save') }}
              </Button>
            </div>
          </FieldGroup>
        </form>
      </CardContent>
    </Card>
  </div>
</template>
