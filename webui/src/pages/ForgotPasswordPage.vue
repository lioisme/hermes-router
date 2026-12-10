<script setup lang="ts">
import { useTimeoutFn } from '@vueuse/core'
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { notifyError, notifySuccess } from '@/lib/notify'
import { authApi, fieldErrors } from '@/api'
import { t } from '@/locales'
import AuthShell from '@/components/layout/AuthShell.vue'
import { LoadingButton, PasswordInput } from '@/lib/components'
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
import { forgotRequestSchema, forgotResetSchema, identityFieldErrors } from '@/forms/schemas'
import { useZodForm } from '@/composables/useZodForm'

/**
 * 忘记密码页(PORTAL_V3 D12)两步流:
 * ① 用户名或邮箱 → 发验证码(202 防枚举);② 码 + 两遍新密码 → 重置 + 全端登出。
 */
const router = useRouter()
// HS-08:跳转延时必须随作用域停 —— 旧形态用户切走页面后仍会被拽回 /login
const goLogin = useTimeoutFn(() => void router.push('/login'), 1200, { immediate: false })
// ZENITH D5:验证码策略匿名面(槽位数随 settings)
const config = usePublicConfigStore()

const step = ref<1 | 2>(1)
const identifier = ref('')
const reqForm = useZodForm(forgotRequestSchema)
const resetForm = useZodForm(forgotResetSchema)
const requesting = ref(false)
const submitting = ref(false)

async function requestCode() {
  const result = reqForm.validate()
  if (!result.ok) return
  requesting.value = true
  try {
    identifier.value = (reqForm.values.username_or_email ?? '').trim()
    // 202 一律,不泄露账号存在性
    await authApi.requestPasswordReset(identifier.value)
    // HORIZON_V1 D7(TST-11):202 成功也必须反馈(中性文案,防枚举)
    notifySuccess('forgot.resetCodeSent')
    step.value = 2
  }
  catch (e) {
    // ZENITH D2:操作失败仅 toast
    notifyError(e)
    reqForm.setErrors(fieldErrors(e, identityFieldErrors({ username: 'username_or_email', email: 'username_or_email' })))
  }
  finally {
    requesting.value = false
  }
}

async function submit() {
  const result = resetForm.validate()
  if (!result.ok) return
  submitting.value = true
  try {
    await authApi.confirmPasswordReset(
      identifier.value,
      resetForm.values.code ?? '',
      resetForm.values.password ?? '',
    )
    // ZENITH D2:成功反馈收敛为 toast,保留既有跳转逻辑
    notifySuccess('forgot.resetDone')
    goLogin.start()
  }
  catch (e) {
    notifyError(e)
    resetForm.setErrors(fieldErrors(e, identityFieldErrors()))
  }
  finally {
    submitting.value = false
  }
}
</script>

<template>
  <AuthShell>
    <Card>
      <CardHeader>
        <h1 class="sr-only">{{ t('forgot.title') }}</h1>
        <CardTitle class="text-xl">
          {{ t('forgot.title') }}
        </CardTitle>
        <CardDescription>
          {{ step === 1 ? t('forgot.subtitleStep1') : t('forgot.subtitleStep2', { identifier }) }}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <!-- ZENITH D2:成功反馈收敛为 toast;两步表单常驻(成功后跳转登录页) -->
        <!-- 步骤①:请求验证码 -->
        <div v-if="step === 1">
          <form
            novalidate
            @submit.prevent="requestCode"
          >
            <FieldGroup>
              <Field :data-invalid="!!reqForm.errors.username_or_email">
                <FieldLabel for="forgot-identifier">{{ t('forgot.identifier') }}</FieldLabel>
                <Input
                  id="forgot-identifier"
                  v-model="reqForm.values.username_or_email"
                  name="username_or_email"
                  autocomplete="username"
                  :aria-invalid="!!reqForm.errors.username_or_email"
                  @input="reqForm.change('username_or_email')"
                  @blur="reqForm.touch('username_or_email')"
                />
                <FieldError v-if="reqForm.showError('username_or_email')" :errors="[reqForm.errorMessage('username_or_email')]" />
</Field>
              <Field>
                <LoadingButton
                  type="submit"
                  data-testid="forgot-req-submit"
                  :loading="requesting"
                  class="w-full"
                >
                  {{ t('forgot.sendCode') }}
                </LoadingButton>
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
        </div>

        <!-- 步骤②:码 + 两遍新密码(要求⑦) -->
        <div v-else>
          <form
            novalidate
            @submit.prevent="submit"
          >
            <FieldGroup>
              <Field :data-invalid="!!resetForm.errors.code">
                <FieldLabel for="forgot-code">{{ t('forgot.code') }}</FieldLabel>
                <InputOTP
                  id="forgot-code"
                  v-model="resetForm.values.code"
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
                <FieldError v-if="resetForm.showError('code')" :errors="[resetForm.errorMessage('code')]" />
</Field>
              <Field :data-invalid="!!resetForm.errors.password">
                <FieldLabel for="forgot-password">{{ t('auth.newPassword') }}</FieldLabel>
                <PasswordInput
                  id="forgot-password"
                  v-model="resetForm.values.password"
                  name="password"
                  autocomplete="new-password"
                  :aria-invalid="!!resetForm.errors.password"
                  @input="resetForm.change('password')"
                  @blur="resetForm.touch('password')"
                />
                <FieldError v-if="resetForm.showError('password')" :errors="[resetForm.errorMessage('password')]" />
</Field>
              <Field :data-invalid="!!resetForm.errors.confirmPassword">
                <FieldLabel for="forgot-confirm">{{ t('auth.confirmPassword') }}</FieldLabel>
                <PasswordInput
                  id="forgot-confirm"
                  v-model="resetForm.values.confirmPassword"
                  name="confirmPassword"
                  autocomplete="new-password"
                  :aria-invalid="!!resetForm.errors.confirmPassword"
                  @input="resetForm.change('confirmPassword')"
                  @blur="resetForm.touch('confirmPassword')"
                />
                <FieldError v-if="resetForm.showError('confirmPassword')" :errors="[resetForm.errorMessage('confirmPassword')]" />
</Field>
              <Field>
                <LoadingButton
                  type="submit"
                  data-testid="forgot-reset-submit"
                  :loading="submitting"
                  class="w-full"
                >
                  {{ t('forgot.resetSubmit') }}
                </LoadingButton>
              </Field>
            </FieldGroup>
          </form>
        </div>
      </CardContent>
    </Card>
  </AuthShell>
</template>
