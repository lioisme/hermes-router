<script setup lang="ts">
import { ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { apiErrorMessage, authApi, fieldErrors, normalizeError } from '@/api'
import { useSessionStore } from '@/stores/session'
import { t } from '@/locales'
import { inviteCodeOf } from '@/lib/domain/invite'
import AuthShell from '@/components/layout/AuthShell.vue'
import { LoadingButton, PasswordInput } from '@/lib/components'
import { Button } from '@/components/ui/button'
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
import { IDENTITY_FIELD_ERRORS, makeRegisterSchema } from '@/forms/schemas'
import { useCountdown } from '@/composables/useCountdown'
import { useZodForm } from '@/composables/useZodForm'
import { verificationTtlMinutes, isValidVerificationCode } from '@/lib/domain/verification'
import { passwordHintParams, usernameHintParams } from '@/lib/domain/policy'
import { usePublicConfigStore } from '@/stores/public-config'

/**
 * 注册页(PORTAL_V3 D12 两步流;ATLAS_V1 D4 邮箱可选):
 * ① 表单注册(email 字段仅 email_enabled 时渲染) → ② 开邮箱验证时录入
 * 6 位验证码(重发倒计时)→ 自动登录进工作台。
 */
const session = useSessionStore()
const config = usePublicConfigStore()
const router = useRouter()
const route = useRoute()

// schema 随公开配置联动(getter 形态,配置晚到时校验规则自动收紧/放宽)
const form = useZodForm(() => makeRegisterSchema(config.emailEnabled))
const submitting = ref(false)
// RUTHENIUM_V1 D11:邀请链接 ?invite= 预填(总闸开时输入框渲染;关闭 = 字段缺席)。
// VELUM_V1 D10:读取走单源 lib/invite.ts(与拼装侧同一键,漂移不可达)。
// 两形态同键:`/invite/<码>`(params)与 `/register?invite=<码>`(query)都读。
function inviteFromRoute(): string {
  return inviteCodeOf(route.params as Record<string, unknown>)
    || inviteCodeOf(route.query as Record<string, unknown>)
}
const inviteCode = ref(inviteFromRoute())
watch([() => route.params, () => route.query], () => {
  const code = inviteFromRoute()
  if (code) inviteCode.value = code
})

// 第二步状态(ATLAS_V1 D4:email 可选)
const step = ref<'form' | 'verify'>('form')
const pending = ref<{ username: string, email?: string, password: string }>({ username: '', email: '', password: '' })
const code = ref('')
const verifying = ref(false)
const resendCooldown = ref(0)
const { start: startResendCountdown } = useCountdown(resendCooldown)

async function submit() {
  const result = form.validate()
  if (!result.ok) return
  // INVITE_REQUIRED_V1:必填时前端先给明确提示(后端同判)
  if (config.inviteRequired && !inviteCode.value.trim()) {
    notifyErrorText(t('auth.inviteRequired'))
    return
  }
  submitting.value = true
  try {
    const body: { username: string, email?: string, password: string, invite?: string } = {
      username: form.values.username ?? '',
      // ATLAS_V1 D4:邮箱关闭时字段整体缺席(非空串)
      ...(config.emailEnabled ? { email: form.values.email ?? '' } : {}),
      password: form.values.password ?? '',
      // RUTHENIUM_V1 D11:邀请码仅在总闸/必填开启时随载荷
      ...((config.inviteEnabled || config.inviteRequired) && inviteCode.value ? { invite: inviteCode.value } : {}),
    }
    const verificationRequired = await session.register(body)
    if (verificationRequired) {
      // HORIZON_V1 D7(TST-10):注册成功但未登录,必须告知下一步
      notifySuccess('auth.registerVerificationSent')
      // 未登录态进入验证码步(login 已被 403 email_not_verified 拦截)
      pending.value = body
      step.value = 'verify'
      return
    }
    notifySuccess('auth.registerSuccess')
    await router.push('/dashboard')
  }
  catch (e) {
    // ZENITH D2:操作失败仅 toast(401 走通用文案,其余按稳定 code 归一)
    const err = normalizeError(e)
    notifyErrorText(err.status === 401
      ? t('auth.invalidCredentials')
      : apiErrorMessage(e))
    // STACK_V1 FM-12:同一稳定码另落**字段位**(吐司说发生了什么,字段说改哪一格)
    form.setErrors(fieldErrors(e, IDENTITY_FIELD_ERRORS))
  }
  finally {
    submitting.value = false
  }
}

async function verify() {
  if (!isValidVerificationCode(code.value ?? '')) {
    notifyErrorText(t('validation.codeRule', { digits: config.verification.codeLength }))
    return
  }
  verifying.value = true
  try {
    await authApi.verifyEmail(pending.value.email ?? '', code.value)
    // 验证通过 → 登录进工作台
    await session.login(pending.value.username, pending.value.password, true)
    notifySuccess('authVerify.success')
    await router.push('/dashboard')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    verifying.value = false
  }
}

async function resend() {
  if (resendCooldown.value > 0) return
  try {
    await authApi.resendVerification(pending.value.username)
    notifySuccess('authVerify.resendSent')
    // ZENITH D5:重发间隔随 settings(public/config 下发)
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
        <h1 class="sr-only">{{ step === 'form' ? t('auth.registerTitle') : t('authVerify.title') }}</h1>
        <CardTitle class="text-xl">
          {{ step === 'form' ? t('auth.registerTitle') : t('authVerify.title') }}
        </CardTitle>
        <CardDescription>
          {{ step === 'form' ? t('auth.registerSubtitle') : t('authVerify.registerIntro', { email: pending.email ?? '' }) }}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <!-- 第二步:验证码 -->
        <div v-if="step === 'verify'">
          <form
            novalidate
            @submit.prevent="verify"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="reg-code">{{ t('authVerify.code') }}</FieldLabel>
                <InputOTP
                  id="reg-code"
                  v-model="code"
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
                <FieldDescription>
                  {{ t('authVerify.codeRules', { digits: config.verification.codeLength, minutes: verificationTtlMinutes() }) }}
                </FieldDescription>
              </Field>
              <Field>
                <LoadingButton
                  type="submit"
                  data-testid="register-verify-submit"
                  :loading="verifying"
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
        </div>

        <!-- 第一步:注册表单 -->
        <template v-else>
          <form
            novalidate
            @submit.prevent="submit"
          >
            <FieldGroup>
              <Field :data-invalid="!!form.errors.username">
                <FieldLabel for="reg-username" required>{{ t('auth.newUsername') }}</FieldLabel>
                <Input
                  id="reg-username"
                  v-model="form.values.username"
                  name="username"
                  autocomplete="username"
                  :aria-invalid="!!form.errors.username"
                  @input="form.change('username')"
                  @blur="form.touch('username')"
                />
                <FieldError v-if="form.showError('username')" :errors="[form.errorMessage('username')]" />
                <FieldDescription>{{ t('auth.newUsernameRules', usernameHintParams(config.validationPolicy)) }}</FieldDescription>
              </Field>

              <!-- RUTHENIUM_V1 D11 / INVITE_REQUIRED_V1:总闸或必填开启时渲染;
                   ?invite= 链接预填;必填由前端与后端双判。 -->
              <Field v-if="config.inviteEnabled || config.inviteRequired">
                <FieldLabel for="reg-invite">
                  {{ t('auth.inviteCode') }}
                  <span v-if="config.inviteRequired" aria-hidden="true">*</span>
                </FieldLabel>
                <Input
                  id="reg-invite"
                  v-model="inviteCode"
                  class="font-mono"
                  autocomplete="off"
                  :placeholder="t('auth.inviteCodePlaceholder')"
                />
              </Field>

              <!-- ATLAS_V1 D4:邮箱字段仅 email_enabled 时渲染 -->
              <Field
                v-if="config.emailEnabled"
                :data-invalid="!!form.errors.email"
              >
                <FieldLabel for="reg-email">{{ t('auth.email') }}</FieldLabel>
                <Input
                  id="reg-email"
                  v-model="form.values.email"
                  name="email"
                  type="email"
                  autocomplete="email"
                  :placeholder="t('auth.emailPlaceholder')"
                  :aria-invalid="!!form.errors.email"
                  @input="form.change('email')"
                  @blur="form.touch('email')"
                />
                <FieldError v-if="form.showError('email')" :errors="[form.errorMessage('email')]" />
</Field>

              <Field :data-invalid="!!form.errors.password">
                <FieldLabel for="reg-password" required>{{ t('auth.password') }}</FieldLabel>
                <PasswordInput
                  id="reg-password"
                  v-model="form.values.password"
                  name="password"
                  autocomplete="new-password"
                  :aria-invalid="!!form.errors.password"
                  @input="form.change('password')"
                  @blur="form.touch('password')"
                />
                <FieldError v-if="form.showError('password')" :errors="[form.errorMessage('password')]" />                <!-- HORIZON D5:密码规则随服务端策略单源;提示走描述行而非 placeholder
                     (REQ-01 移动档 375px 下 placeholder 被后缀按钮截断 = 读不全) -->
                <FieldDescription v-else>
                  {{ t('auth.passwordRules', passwordHintParams(config.validationPolicy)) }}
                </FieldDescription>
              </Field>

              <Field :data-invalid="!!form.errors.confirmPassword">
                <FieldLabel for="reg-confirm">{{ t('auth.confirmPassword') }}</FieldLabel>
                <PasswordInput
                  id="reg-confirm"
                  v-model="form.values.confirmPassword"
                  name="confirmPassword"
                  autocomplete="new-password"
                  :aria-invalid="!!form.errors.confirmPassword"
                  @input="form.change('confirmPassword')"
                  @blur="form.touch('confirmPassword')"
                />
                <FieldError v-if="form.showError('confirmPassword')" :errors="[form.errorMessage('confirmPassword')]" />
</Field>

              <Field>
                <LoadingButton
                  type="submit"
                  data-testid="register-submit"
                  :loading="submitting"
                  class="w-full"
                >
                  {{ submitting ? t('auth.submitting') : t('auth.submitRegister') }}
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
        </template>
      </CardContent>
    </Card>
  </AuthShell>
</template>
