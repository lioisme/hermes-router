<script setup lang="ts">
import { TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { ref } from 'vue'
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { authApi, normalizeError } from '@/api'
import { postLoginTarget } from '@/router/guards'
import { useSessionStore } from '@/stores/session'
import { usePublicConfigStore } from '@/stores/public-config'
import { useCountdown } from '@/composables/useCountdown'
import { t } from '@/locales'
import { inviteCodeOf } from '@/lib/domain/invite'
import { LoadingButton, OAuthButtonGroup } from '@/lib/components'
import AuthShell from '@/components/layout/AuthShell.vue'
import { PasswordInput } from '@/lib/components'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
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
import { loginSchema } from '@/forms/schemas'
import { useZodForm } from '@/composables/useZodForm'

const session = useSessionStore()
const config = usePublicConfigStore()
const router = useRouter()
const route = useRoute()

const form = useZodForm(loginSchema)
const submitting = ref(false)
const remember = ref(true)
/** PORTAL_V3 D12:email_not_verified → 引导验证邮箱(ZENITH D2:状态引导卡保留,错误细节走 toast) */
const unverifiedIdentifier = ref<string | null>(null)
/** HARMONY_V1 D8:/register 关闭态直访重定向而来的提示(一次性) */
const signupClosed = ref(route.query.signupClosed === '1')
// VELUM_V1 D10:被邀请人被洗到登录页后,注册入口把码带回 /register(守卫同批透传)
const registerTarget = computed(() => {
  const invite = inviteCodeOf(route.query as Record<string, unknown>)
  return invite
    ? { path: `/invite/${encodeURIComponent(invite)}` }
    : '/register'
})


async function submit() {
  unverifiedIdentifier.value = null
  const result = form.validate()
  if (!result.ok) return
  submitting.value = true
  try {
    await session.login(
      form.values.username ?? '',
      form.values.password ?? '',
      remember.value,
    )
    notifySuccess('auth.welcomeBack')
    await router.push(postLoginTarget(route.query as Record<string, unknown>))
  }
  catch (e) {
    const err = normalizeError(e)
    if (err.status === 401) {
      notifyErrorText(t('auth.invalidCredentials'))
    }
    else if (err.code === 'email_not_verified') {
      // ZENITH D2:错误细节 toast;「去验证邮箱」CTA 卡为状态引导,保留
      unverifiedIdentifier.value = form.values.username ?? ''
      notifyError(e)
    }
    else {
      // 429/网络/服务端错误 → 本地化文案（HARDEN_V1 T4.4：429 带 Retry-After 秒数）
      notifyError(e)
    }
  }
  finally {
    submitting.value = false
  }
}

// ── 业主令②:邮箱验证码登录(默认停用;config.emailOtpLoginEnabled 驱动)──
const otpEmail = ref('')
const otpCode = ref('')
const otpSending = ref(false)
const otpSubmitting = ref(false)
const otpSent = ref(false)
const otpCooldown = ref(0)
const otpCountdown = useCountdown(otpCooldown)

async function sendOtp(): Promise<void> {
  const email = otpEmail.value.trim()
  if (!email.includes('@') || otpSending.value || otpCooldown.value > 0) return
  otpSending.value = true
  try {
    await authApi.emailOtpRequest(email)
    otpSent.value = true
    notifySuccess('auth.emailOtpSent')
    otpCooldown.value = 60
    otpCountdown.start()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    otpSending.value = false
  }
}

async function submitOtp(): Promise<void> {
  const email = otpEmail.value.trim()
  const code = otpCode.value.trim()
  if (!email.includes('@') || !code) {
    notifyErrorText(t('auth.emailOtpInvalid'))
    return
  }
  otpSubmitting.value = true
  try {
    await session.loginWithEmailCode(email, code, remember.value)
    notifySuccess('auth.welcomeBack')
    await router.push(postLoginTarget(route.query as Record<string, unknown>))
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    otpSubmitting.value = false
  }
}
</script>

<template>
  <AuthShell>
    <Card>
      <CardHeader>
        <h1 class="sr-only">{{ t('auth.loginTitle') }}</h1>
        <CardTitle class="text-xl">
          {{ t('auth.loginTitle') }}
        </CardTitle>
        <CardDescription>{{ t('auth.loginSubtitle') }}</CardDescription>
      </CardHeader>
      <CardContent>
        <!-- HARMONY_V1 D8:站内注册关闭提示(经 /register 重定向携参) -->
        <Alert
          v-if="signupClosed"
          class="mb-4"
        >
          <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
          <AlertDescription>{{ t('common.errRegistrationDisabled') }}</AlertDescription>
        </Alert>
        <!-- ZENITH D2:email_not_verified 状态引导卡(功能性引导保留;错误细节走 toast) -->
        <Alert
          v-if="unverifiedIdentifier"
          class="mb-4"
        >
          <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
          <AlertDescription>
            {{ t('common.errEmailNotVerified') }}
            <RouterLink
              :to="`/verify-email?username=${encodeURIComponent(unverifiedIdentifier)}`"
              class="mt-2 inline-block underline underline-offset-4"
            >
              {{ t('authVerify.goVerify') }}
            </RouterLink>
          </AlertDescription>
        </Alert>
        <!-- HARMONY_V1 D8:纯 OAuth 态(login_password_enabled=false)隐藏密码表单 -->
        <form
          v-if="config.loginPasswordEnabled"
          novalidate
          @submit.prevent="submit"
        >
          <FieldGroup>
            <Field :data-invalid="!!form.errors.username">
              <FieldLabel for="login-username" required>{{ t('auth.username') }}</FieldLabel>
              <Input
                id="login-username"
                v-model="form.values.username"
                name="username"
                autocomplete="username"
                :placeholder="t('auth.usernamePlaceholder')"
                :aria-invalid="!!form.errors.username"
                @input="form.change('username')"
                @blur="form.touch('username')"
              />
              <FieldError v-if="form.showError('username')" :errors="[form.errorMessage('username')]" />
</Field>

            <Field :data-invalid="!!form.errors.password">
              <FieldLabel for="login-password" required>{{ t('auth.password') }}</FieldLabel>
              <PasswordInput
                id="login-password"
                v-model="form.values.password"
                name="password"
                autocomplete="current-password"
                :aria-invalid="!!form.errors.password"
                @input="form.change('password')"
                @blur="form.touch('password')"
              />
              <FieldError v-if="form.showError('password')" :errors="[form.errorMessage('password')]" />
</Field>

            <!-- MOLYBDENUM_V1 D1:控件与 FieldLabel **兄弟关系** —— FieldLabel 自带
                 `has-data-[state=checked]` 底衬(choice-card 语义),包裹控件 = 整行染色。
                 正解范式同 `UsersPage.vue` 的水平 Field;禁回退裸 Label(V205/CHR-09b)。 -->
            <Field orientation="horizontal">
              <Checkbox
                id="login-remember"
                :model-value="remember"
                @update:model-value="(val: boolean | 'indeterminate') => (remember = val === true)"
              />
              <FieldLabel
                for="login-remember"
                class="text-sm font-medium"
              >
                {{ t('auth.remember') }}
              </FieldLabel>
            </Field>

            <Field>
              <LoadingButton
                type="submit"
                data-testid="login-submit"
                :loading="submitting"
                class="w-full"
              >
                {{ submitting ? t('auth.submitting') : t('auth.submitLogin') }}
              </LoadingButton>
            </Field>
          </FieldGroup>
        </form>
        <!-- 业主令②:邮箱验证码登录(独立开关,默认停用;与密码/第三方并列) -->
        <div
          v-if="config.emailOtpLoginEnabled"
          class="mt-6 border-t pt-6"
          data-testid="login-email-otp"
        >
          <h2 class="mb-4 text-base font-medium">
            {{ t('auth.emailOtpTitle') }}
          </h2>
          <form
            novalidate
            @submit.prevent="submitOtp"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="login-otp-email" required>{{ t('auth.email') }}</FieldLabel>
                <Input
                  id="login-otp-email"
                  v-model="otpEmail"
                  name="email"
                  type="email"
                  autocomplete="email"
                  :placeholder="t('auth.emailPlaceholder')"
                />
              </Field>
              <Field>
                <FieldLabel for="login-otp-code" required>{{ t('auth.emailOtpCode') }}</FieldLabel>
                <div class="flex gap-2">
                  <Input
                    id="login-otp-code"
                    v-model="otpCode"
                    name="one-time-code"
                    autocomplete="one-time-code"
                    inputmode="numeric"
                    class="min-w-0 flex-1"
                  />
                  <Button
                    type="button"
                    variant="outline"
                    data-testid="login-otp-send"
                    :disabled="otpSending || otpCooldown > 0 || !otpEmail.includes('@')"
                    @click="sendOtp"
                  >
                    {{ otpCooldown > 0 ? t('auth.emailOtpResend', { s: otpCooldown }) : t('auth.emailOtpSend') }}
                  </Button>
                </div>
                <FieldDescription v-if="otpSent">
                  {{ t('auth.emailOtpSent') }}
                </FieldDescription>
              </Field>
              <Field>
                <LoadingButton
                  type="submit"
                  data-testid="login-otp-submit"
                  class="w-full"
                  :loading="otpSubmitting"
                >
                  {{ t('auth.emailOtpSubmit') }}
                </LoadingButton>
              </Field>
            </FieldGroup>
          </form>
        </div>
        <!-- AURUM_V1 D8 / HARMONY_V1 D7:OAuth 独立登录通道(login_password_enabled
             不拦);VANTAGE_V1 D9(VO-05):按钮组落 OAuth 域组件 —— 发起一律经
             域内 oauthApi.start(旧「页内直调身份 API」形态退役) -->
        <div class="mt-4">
          <OAuthButtonGroup />
        </div>
        <FieldDescription
          v-if="config.loginPasswordEnabled"
          class="mt-4 text-center"
        >
          <!-- PORTAL_V3 D12:忘记密码入口 -->
          <RouterLink
            to="/forgot-password"
            class="mr-3 underline underline-offset-4 hover:text-foreground"
          >
            {{ t('forgot.title') }}
          </RouterLink>
          <!-- CRAFT_V1 D11 / HARMONY_V1 D8: 站内注册开关关闭时隐藏入口(路由守卫 + 403 兜底) -->
          <RouterLink
            v-if="config.registrationEnabled"
            :to="registerTarget"
            class="underline underline-offset-4 hover:text-foreground"
          >
            {{ t('auth.toRegister') }}
          </RouterLink>
        </FieldDescription>
      </CardContent>
    </Card>
  </AuthShell>
</template>
