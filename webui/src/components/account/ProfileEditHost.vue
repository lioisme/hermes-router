<script setup lang="ts">
/**
 * CLARITY_V1 D6(业主要求⑤):个人资料页的自助编辑弹层宿主(改名 / 换绑邮箱两步 / 改密)。
 *
 * 内容自 `SettingsPage.vue` 的 account/security 两个 Tab **整迁**(非复制):设置页此后
 * 只留「外观 + API 接入」,身份与凭证的唯一编辑面 = `/user/:id`。
 * 提交语义逐条保持原状(PORTAL_V3 D4/D5 + SUMMIT D4 吐司先于会话刷新 + AURUM D8 首次设密免验)。
 *
 * `data-testid` 前缀仍为 `settings-`:j05/j06 旅程与 e2e 选择器以此为锚,
 * 改标识 = 纯 churn 且会让历史截图基线失效,故保留(标识是契约,不是归属声明)。
 */
import { ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { authApi, fieldErrors } from '@/api'
import { t } from '@/locales'
import { isValidVerificationCode } from '@/lib/domain/verification'
import { useSessionStore } from '@/stores/session'
import { usePublicConfigStore } from '@/stores/public-config'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { profileEditState, useProfileEdit } from '@/composables/useProfileEdit'
import { useZodForm } from '@/composables/useZodForm'
import { changeEmailSchema, changePasswordSchema, changeUsernameSchema, identityFieldErrors } from '@/forms/schemas'
import PasswordInput from '@/components/app/PasswordInput.vue'
import { Button } from '@/components/ui/button'
import { LoadingButton } from '@/lib/components'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { InputOTP, InputOTPGroup, InputOTPSlot } from '@/components/ui/input-otp'
import { notifyError, notifyErrorText, notifySuccess, notifyWarn } from '@/lib/notify'

const session = useSessionStore()
const config = usePublicConfigStore()
const router = useRouter()
const { close } = useProfileEdit()

const usernameForm = useZodForm(changeUsernameSchema)
const usernameBusy = ref(false)

const emailForm = useZodForm(changeEmailSchema)
const emailBusy = ref(false)
const emailStep = ref<1 | 2>(1)
const emailCode = ref('')
const newEmail = ref('')

const passwordForm = useZodForm(changePasswordSchema)
const passwordBusy = ref(false)

/** false = 无密码账号(OAuth-only):设密按钮形态与提示文案切换(VANTAGE D7) */
const passwordSet = () => session.me?.password_set !== false

// 打开时播种表单(逐条沿用 SettingsPage 的 open* 行为)
watch(() => profileEditState.username, (v) => {
  if (!v) return
  usernameForm.values.username = session.displayName
  usernameForm.values.current_password = ''
  usernameForm.clearAllErrors()
})
watch(() => profileEditState.email, (v) => {
  if (!v) return
  emailStep.value = 1
  emailForm.values.new_email = ''
  emailForm.values.current_password = ''
  emailForm.clearAllErrors()
  emailCode.value = ''
})
watch(() => profileEditState.password, (v) => {
  if (!v) return
  passwordForm.values.current_password = ''
  passwordForm.values.password = ''
  passwordForm.values.confirmPassword = ''
  passwordForm.clearAllErrors()
})

async function submitUsername() {
  if (!usernameForm.validate().ok) return
  usernameBusy.value = true
  try {
    await authApi.changeUsername(
      usernameForm.values.username ?? '',
      usernameForm.values.current_password ?? '',
    )
    close('username')
    // SUMMIT_V1 D4:成功吐司即时呈现;会话快照刷新为尽力而为,失败不改写成功判定
    notifySuccess('settings.usernameChanged')
    await session.fetchMe().catch(() => notifyWarn('common.meRefreshFail'))
  }
  catch (e) {
    notifyError(e)
    usernameForm.setErrors(fieldErrors(e, identityFieldErrors()))
  }
  finally {
    usernameBusy.value = false
  }
}

async function submitEmailRequest() {
  if (!emailForm.validate().ok) return
  emailBusy.value = true
  try {
    newEmail.value = emailForm.values.new_email ?? ''
    await authApi.changeEmail(newEmail.value, emailForm.values.current_password ?? '')
    notifySuccess('authVerify.resendSent')
    emailStep.value = 2
  }
  catch (e) {
    notifyError(e)
    emailForm.setErrors(fieldErrors(e, identityFieldErrors({ email: 'new_email' })))
  }
  finally {
    emailBusy.value = false
  }
}

async function submitEmailConfirm() {
  if (!isValidVerificationCode(emailCode.value ?? '')) {
    notifyErrorText(t('validation.codeRule', { digits: config.verification.codeLength }))
    return
  }
  emailBusy.value = true
  try {
    await authApi.changeEmailConfirm(newEmail.value, emailCode.value)
  }
  catch (e) {
    notifyError(e)
    return
  }
  finally {
    emailBusy.value = false
  }
  // PINNACLE_V1 D5·V6:成功 → 关窗 → toast → fetchMe 单独 catch 静默
  close('email')
  notifySuccess('settings.emailChanged')
  await session.fetchMe().catch(() => notifyWarn('common.meRefreshFail'))
}

async function submitPassword() {
  if (!passwordForm.validate().ok) return
  passwordBusy.value = true
  try {
    await authApi.changePassword(
      passwordForm.values.current_password ?? '',
      passwordForm.values.password ?? '',
    )
    close('password')
    notifySuccess('settings.passwordChanged')
    // token_version 已 bump:全端登出,本地会话同步失效
    session.reset()
    await router.push('/login')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    passwordBusy.value = false
  }
}
</script>

<template>
  <!-- 改名弹层 -->
  <Dialog
    :open="profileEditState.username"
    @update:open="profileEditState.username = $event"
  >
    <DialogContent :class="DIALOG_WIDTH.sm">
      <DialogHeader>
        <DialogTitle>{{ t('settings.editUsername') }}</DialogTitle>
      </DialogHeader>
      <form
        novalidate
        class="flex flex-col gap-4"
        @submit.prevent="submitUsername"
      >
        <Field :data-invalid="!!usernameForm.errors.username">
          <FieldLabel for="set-username">{{ t('settings.newUsername') }}</FieldLabel>
          <Input
            id="set-username"
            v-model="usernameForm.values.username"
            name="username"
            autocomplete="username"
            @input="usernameForm.change('username')"
            @blur="usernameForm.touch('username')"
          />
          <FieldError v-if="usernameForm.showError('username')" :errors="[usernameForm.errorMessage('username')]" />
</Field>
        <Field :data-invalid="!!usernameForm.errors.current_password">
          <FieldLabel for="set-username-pw">{{ t('settings.currentPassword') }}</FieldLabel>
          <PasswordInput
            id="set-username-pw"
            v-model="usernameForm.values.current_password"
            name="current_password"
            autocomplete="current-password"
            @input="usernameForm.change('current_password')"
            @blur="usernameForm.touch('current_password')"
          />
          <FieldError v-if="usernameForm.showError('current_password')" :errors="[usernameForm.errorMessage('current_password')]" />
</Field>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            @click="close('username')"
          >
            {{ t('common.cancel') }}
          </Button>
          <LoadingButton
            type="submit"
            data-testid="settings-username-submit"
            :loading="usernameBusy"
          >
            {{ t('common.save') }}
          </LoadingButton>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>

  <!-- 换绑两步弹层(未绑邮箱时同一弹层即「绑定邮箱」入口) -->
  <Dialog
    :open="profileEditState.email"
    @update:open="profileEditState.email = $event"
  >
    <DialogContent :class="DIALOG_WIDTH.sm">
      <DialogHeader>
        <DialogTitle>{{ session.email ? t('settings.editEmail') : t('settings.bindEmail') }}</DialogTitle>
        <DialogDescription v-if="emailStep !== 1">
          {{ t('settings.editEmailCodeSent', { email: newEmail }) }}
        </DialogDescription>
      </DialogHeader>
      <form
        v-if="emailStep === 1"
        novalidate
        class="flex flex-col gap-4"
        @submit.prevent="submitEmailRequest"
      >
        <Field :data-invalid="!!emailForm.errors.new_email">
          <FieldLabel for="set-email">{{ t('settings.newEmail') }}</FieldLabel>
          <Input
            id="set-email"
            v-model="emailForm.values.new_email"
            name="new_email"
            type="email"
            autocomplete="email"
            @input="emailForm.change('new_email')"
            @blur="emailForm.touch('new_email')"
          />
          <FieldError v-if="emailForm.showError('new_email')" :errors="[emailForm.errorMessage('new_email')]" />
</Field>
        <Field :data-invalid="!!emailForm.errors.current_password">
          <FieldLabel for="set-email-pw">{{ t('settings.currentPassword') }}</FieldLabel>
          <PasswordInput
            id="set-email-pw"
            v-model="emailForm.values.current_password"
            name="current_password"
            autocomplete="current-password"
            @input="emailForm.change('current_password')"
            @blur="emailForm.touch('current_password')"
          />
          <FieldError v-if="emailForm.showError('current_password')" :errors="[emailForm.errorMessage('current_password')]" />
</Field>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            @click="close('email')"
          >
            {{ t('common.cancel') }}
          </Button>
          <LoadingButton
            type="submit"
            data-testid="settings-email-submit"
            :loading="emailBusy"
          >
            {{ t('settings.sendCode') }}
          </LoadingButton>
        </DialogFooter>
      </form>
      <form
        v-else
        novalidate
        class="flex flex-col gap-4"
        @submit.prevent="submitEmailConfirm"
      >
        <Field>
          <FieldLabel for="set-email-code">{{ t('authVerify.code') }}</FieldLabel>
          <InputOTP
            id="set-email-code"
            v-model="emailCode"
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
        </Field>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            @click="close('email')"
          >
            {{ t('common.cancel') }}
          </Button>
          <LoadingButton
            type="submit"
            data-testid="settings-email-verify-submit"
            :loading="emailBusy"
          >
            {{ t('common.save') }}
          </LoadingButton>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>

  <!-- 改密弹层(旧密码 + 两遍新密码;AURUM D8 无密码账号首次设密免验当前密码) -->
  <Dialog
    :open="profileEditState.password"
    @update:open="profileEditState.password = $event"
  >
    <DialogContent :class="DIALOG_WIDTH.sm">
      <DialogHeader>
        <DialogTitle>{{ passwordSet() ? t('settings.changePassword') : t('oauth.setPassword') }}</DialogTitle>
      </DialogHeader>
      <form
        novalidate
        class="flex flex-col gap-4"
        @submit.prevent="submitPassword"
      >
        <Field
          v-if="passwordSet()"
          :data-invalid="!!passwordForm.errors.current_password"
        >
          <FieldLabel for="set-pw-old">{{ t('settings.currentPassword') }}</FieldLabel>
          <PasswordInput
            id="set-pw-old"
            v-model="passwordForm.values.current_password"
            name="current_password"
            autocomplete="current-password"
            @input="passwordForm.change('current_password')"
            @blur="passwordForm.touch('current_password')"
          />
          <FieldError v-if="passwordForm.showError('current_password')" :errors="[passwordForm.errorMessage('current_password')]" />
</Field>
        <Field :data-invalid="!!passwordForm.errors.password">
          <FieldLabel for="set-pw-new">{{ t('auth.newPassword') }}</FieldLabel>
          <PasswordInput
            id="set-pw-new"
            v-model="passwordForm.values.password"
            name="password"
            autocomplete="new-password"
            @input="passwordForm.change('password')"
            @blur="passwordForm.touch('password')"
          />
          <FieldError v-if="passwordForm.showError('password')" :errors="[passwordForm.errorMessage('password')]" />
</Field>
        <Field :data-invalid="!!passwordForm.errors.confirmPassword">
          <FieldLabel for="set-pw-confirm">{{ t('auth.confirmPassword') }}</FieldLabel>
          <PasswordInput
            id="set-pw-confirm"
            v-model="passwordForm.values.confirmPassword"
            name="confirmPassword"
            autocomplete="new-password"
            @input="passwordForm.change('confirmPassword')"
            @blur="passwordForm.touch('confirmPassword')"
          />
          <FieldError v-if="passwordForm.showError('confirmPassword')" :errors="[passwordForm.errorMessage('confirmPassword')]" />
</Field>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            @click="close('password')"
          >
            {{ t('common.cancel') }}
          </Button>
          <LoadingButton
            type="submit"
            data-testid="settings-password-submit"
            :loading="passwordBusy"
          >
            {{ t('common.save') }}
          </LoadingButton>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
