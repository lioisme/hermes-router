<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { authApi, fieldErrors } from '@/api'
import { t } from '@/locales'
import AuthShell from '@/components/layout/AuthShell.vue'
import { Button } from '@/components/ui/button'
import { LoadingButton } from '@/lib/components'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Field,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
} from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { InputOTP, InputOTPGroup, InputOTPSlot } from '@/components/ui/input-otp'
import { usePublicConfigStore } from '@/stores/public-config'
import { useSessionStore } from '@/stores/session'
import { emailVerifySchema, identityFieldErrors } from '@/forms/schemas'
import { useCountdown } from '@/composables/useCountdown'
import { useZodForm } from '@/composables/useZodForm'
import { notifyError, notifyErrorText, notifySuccess, notifyWarn } from '@/lib/notify'

/**
 * 验证邮箱页(PORTAL_V3 D12):6 位验证码录入 + 重发倒计时。
 * 注册后自动登录态与登录被拒(email_not_verified)的未登录态皆可达。
 */
const route = useRoute()
// ZENITH D5:验证码策略匿名面(槽位数/倒计时/文案参数化)
const config = usePublicConfigStore()
// PINNACLE_V1 D5·V2:登录态验证成功即刷会话快照(「未验证」徽标零手刷)
const session = useSessionStore()
const router = useRouter()

const form = useZodForm(emailVerifySchema)
const submitting = ref(false)
const resendCooldown = ref(0)
const { start: startResendCountdown } = useCountdown(resendCooldown)

onMounted(() => {
  const pre = route.query.email ?? route.query.username
  if (typeof pre === 'string' && pre) form.values.username_or_email = pre
})

async function submit() {
  const result = form.validate()
  if (!result.ok) return
  submitting.value = true
  try {
    await authApi.verifyEmail(
      form.values.username_or_email ?? '',
      form.values.code ?? '',
    )
    notifySuccess('authVerify.success')
    // PINNACLE_V1 D5·V2:登录态验证成功 → 会话快照即时刷新(徽标即改即动)
    if (session.isAuthed) await session.fetchMe().catch(() => notifyWarn('common.meRefreshFail'))
    // 已登录态回工作台;未登录态去登录
    void router.push('/usage')
  }
  catch (e) {
    // ZENITH D2:操作失败仅 toast
    notifyError(e)
    // STACK_V1 FM-12:同一码另落字段位(标识位在本页叫 username_or_email)
    form.setErrors(fieldErrors(e, identityFieldErrors({ username: 'username_or_email' })))
  }
  finally {
    submitting.value = false
  }
}

async function resend() {
  if (resendCooldown.value > 0) return
  const identifier = (form.values.username_or_email ?? '').trim()
  if (!identifier) {
    notifyErrorText(t('authVerify.needIdentifier'))
    return
  }
  try {
    await authApi.resendVerification(identifier)
    notifySuccess('authVerify.resendSent')
    // ZENITH D5:重发间隔随 settings
    resendCooldown.value = config.verification.resendIntervalSecs
    startResendCountdown()
  }
  catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <AuthShell>
    <Card>
      <CardHeader>
        <h1 class="sr-only">{{ t('authVerify.title') }}</h1>
        <CardTitle class="text-xl">
          {{ t('authVerify.title') }}
        </CardTitle>
        <CardDescription>{{ t('authVerify.subtitle') }}</CardDescription>
      </CardHeader>
      <CardContent>
        <form
          novalidate
          @submit.prevent="submit"
        >
          <FieldGroup>
            <Field :data-invalid="!!form.errors.username_or_email">
              <FieldLabel for="verify-identifier">{{ t('authVerify.identifier') }}</FieldLabel>
              <Input
                id="verify-identifier"
                v-model="form.values.username_or_email"
                name="username_or_email"
                autocomplete="username"
                :aria-invalid="!!form.errors.username_or_email"
                @input="form.change('username_or_email')"
                @blur="form.touch('username_or_email')"
              />
              <FieldError v-if="form.showError('username_or_email')" :errors="[form.errorMessage('username_or_email')]" />
</Field>

            <Field :data-invalid="!!form.errors.code">
              <FieldLabel for="verify-code">{{ t('authVerify.code') }}</FieldLabel>
              <InputOTP
                id="verify-code"
                v-model="form.values.code"
                :maxlength="config.verification.codeLength"
                class="justify-start"
              >
                <InputOTPGroup>
                  <!-- ZENITH D5:槽位数随 settings(缺省 6) -->
                  <InputOTPSlot
                    v-for="i in config.verification.codeLength"
                    :key="i"
                    :index="i - 1"
                  />
                </InputOTPGroup>
              </InputOTP>
              <FieldError v-if="form.showError('code')" :errors="[form.errorMessage('code')]" />
            </Field>

            <Field>
              <LoadingButton
                type="submit"
                data-testid="verify-submit"
                :loading="submitting"
                class="w-full"
              >
                {{ t('authVerify.submit') }}
              </LoadingButton>
              <FieldDescription class="text-center">
                <!-- SPECTRUM D6:裸 button 标签 → Button variant=link -->
                <Button
                  type="button"
                  variant="link"
                  size="xs"
                  class="h-auto p-0"
                  :disabled="resendCooldown > 0"
                  @click="resend"
                >
                  {{ resendCooldown > 0
                    ? t('authVerify.resendIn', { seconds: resendCooldown })
                    : t('authVerify.resend') }}
                </Button>
              </FieldDescription>
              <FieldDescription class="text-center">
                <RouterLink
                  to="/login"
                  class="underline underline-offset-4 hover:text-foreground"
                >
                  {{ t('auth.toLogin') }}
                </RouterLink>
              </FieldDescription>
            </Field>
          </FieldGroup>
        </form>
      </CardContent>
    </Card>
  </AuthShell>
</template>
