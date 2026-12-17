<script setup lang="ts">
/**
 * TENNESSINE_V1 D1(第一百一十六次业主令①):上游授权流共享面板 —— 用户面
 * (CredentialsPage)与管理面(ProviderCredentialsPanel)**同构单源**。
 *
 * 病根修复:原 CredentialsPage 排他 v-if 链(`pasteKinds.length > 0` 在前,
 * `flows.length > 0` 在后)令声明了任一手贴类型的驱动的 OAuth 分支结构性
 * 不可达;抽出本组件后授权块与手贴块**共存**(OAuth 主位 + 手贴兜底,
 * 业主 Q-1 拍板留痕)。
 *
 * 功能域(整体自 CredentialsPage 原样搬迁,行为零改):
 *  * 流型呈现单源 = `instance.oauth.flows`(授权码/设备码/直回令牌 → 发起授权;
 *    qr → 扫码;sms → 手机号)—— FND-5 禁按驱动 id 特判;
 *  * SEABORGIUM D6 自动监听三态(envelope.interval 长轮询 complete);
 *  * LANTHANUM D11 粘贴回跳 URL/令牌完成通道(direct_token 主路径 / 授权码兜底);
 *  * LANTHANUM captcha_gated 人机验证提示(人机验证在原站完成);
 *  * COPERNICIUM S06(G7-T1,令⑩):铸造流两步化呈现 —— 步骤一「扫码或点击按钮
 *    前往授权」(QR 居中默认为主,跳转按钮为辅,Q-S06-4 自动发起一次)+ 步骤二
 *    「复制完整回跳 URL 键入输入框完成」(粘贴通道升步骤二主路径)。
 */
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { providerInstancesApi } from '@/api'
import type { OAuthFlowEnvelope } from '@/api'
import { useCountdown } from '@/composables/useCountdown'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { InputGroup, InputGroupAddon, InputGroupButton } from '@/components/ui/input-group'
import { AppTooltip, PasswordInput } from '@/lib/components'
import { SendHorizontal } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import QrCode from '@/components/app/QrCode.vue'

const props = defineProps<{
  /** 实例专业 ID(`pi_…`;start/complete 调用主键) */
  instanceUid: string
  /** 实例 DTO `oauth` 面(`{ id, flows }`;null = 无铸造腿) */
  oauth: { id: string, flows: string[], sms_password_required?: boolean } | null
  /** `credential_acquisition` 声明 captcha_gated 位(授权前原站人机验证提示) */
  captchaGated?: boolean
  /** 凭证备注(随 complete 落行;宿主 label 输入透传) */
  label?: string
  /** 管理面前缀(/admin);缺省用户面(/v1) */
  admin?: boolean
  /** 宿主对话框开合态(关闭即复位内部流态,与旧 `watch(dialogOpen)` 同律) */
  active?: boolean
}>()

const emit = defineEmits<{ created: [] }>()

const oauthProviders = computed(() => props.oauth)
const flows = computed<string[]>(() => oauthProviders.value?.flows ?? [])
// MEITNERIUM_V1 D1:direct_token(直回令牌,TRAE)复用授权码同一套「打开授权页 +
// 粘贴回跳 URL/令牌」交互(start → window.open(flow.url) → complete 粘贴通道)。
const hasAuthorizationFlow = computed(() => flows.value.includes('authorization_code') || flows.value.includes('device_code') || flows.value.includes('direct_token'))
const hasQrFlow = computed(() => flows.value.includes('qr'))
const hasSmsFlow = computed(() => flows.value.includes('sms'))
const smsPassword = ref('')
/** 短信验证码:发码后由用户填回;complete 时随 code 上送(驱动侧密码腿失败也用它回退)。 */
const smsCode = ref('')
const smsPasswordRequired = computed(() => oauthProviders.value?.sms_password_required === true)

// TENNESSINE_V1 D2(2026-11-08 业主令②③「每家单一方式 + 自动添加」):
// 粘贴通道对 `direct_token` 与 `authorization_code` 开放 —— 这两类流的上游
// 都硬校验**本机回环回调**(上游客户端实测白名单),LAN 场景浏览器
// 落到用户本机 ⇒ 网关收不到;网关可达(同机/隧道)时自动监听仍会先落地,
// 粘贴只是用户机器到不了网关时的兜底。`device_code`/`qr`/`sms` 无此面。
const pasteCode = ref('')
const pasteEnabled = computed(() => flows.value.includes('direct_token') || flows.value.includes('authorization_code'))

const flow = ref<OAuthFlowEnvelope | null>(null)
const smsPhone = ref('')

async function startOAuth() {
  const provider = oauthProviders.value
  if (!provider || !props.instanceUid) return
  try {
    const r = await providerInstancesApi.oauthStart(props.instanceUid, provider.id, props.admin === true)
    flow.value = r
    if (r.url) window.open(r.url, '_blank', 'noopener')
    schedulePoll() // SEABORGIUM D6:自动监听授权码回调落地
  }
  catch (e) {
    notifyError(e)
  }
}

/** FERMIUM_V1 D7(令⑧):扫码流(QrCode 单源出码;授权串零第三方)。
 * S06 Q-S06-4:silent = 自动发起腿,失败静默回落手动按钮(不弹错)。 */
async function startQr(silent = false) {
  const provider = oauthProviders.value
  if (!provider || !props.instanceUid) return
  try {
    flow.value = await providerInstancesApi.oauthStartQr(props.instanceUid, provider.id, props.admin === true)
    schedulePoll() // SEABORGIUM D6:扫码后自动监听
  }
  catch (e) {
    if (!silent) notifyError(e)
  }
}

/** FERMIUM_V1 D7(令⑧):短信流(手机号 → 发起 → 轮询完成)。
 * S06(G7-T2,令⑩):发码成功进 60s 冷却 —— 计时器单源 `useCountdown`(V60,
 * 组件禁自持 setInterval)。 */
const SMS_COOLDOWN_SECS = 60
const smsCooldown = ref(0)
const smsCountdown = useCountdown(smsCooldown)

async function startSms() {
  const provider = oauthProviders.value
  if (!props.instanceUid || !smsPhone.value.trim()) return
  if (smsPasswordRequired.value && !smsPassword.value) return
  try {
    flow.value = await providerInstancesApi.oauthStartSms(
      props.instanceUid, provider!.id, smsPhone.value.trim(), props.admin === true,
      smsPasswordRequired.value ? smsPassword.value : undefined,
    )
    smsCooldown.value = SMS_COOLDOWN_SECS
    smsCountdown.start()
    schedulePoll() // SEABORGIUM D6:短信流自动监听
  }
  catch (e) {
    notifyError(e)
  }
}

async function completeOAuth() {
  stopListen() // 手动确认兜底 ⇒ 停自动监听(SEABORGIUM D6)
  if (!flow.value?.flow_id || !props.instanceUid) return
  try {
    const r = await providerInstancesApi.oauthComplete(props.instanceUid, {
      flow_id: flow.value.flow_id,
      code: smsCode.value.trim() || undefined,
      poll_credential: flow.value.poll_credential,
      label: props.label?.trim() || undefined,
    }, props.admin === true)
    if (r.status === 'created') {
      reset()
      notifySuccess('common.createSuccess')
      emit('created')
    }
    else {
      notifySuccess('provider.oauthPending')
    }
  }
  catch (e) {
    notifyError(e)
  }
}

/** 粘贴通道完成:与手动确认同一 complete 端点,差异仅 `code` 入参。 */
async function completeWithPaste() {
  stopListen() // 粘贴即人工落地 ⇒ 停自动监听(与 completeOAuth 同律)
  if (!flow.value?.flow_id || !props.instanceUid) return
  const code = pasteCode.value.trim()
  if (!code) return
  try {
    const r = await providerInstancesApi.oauthComplete(props.instanceUid, {
      flow_id: flow.value.flow_id,
      code,
      poll_credential: flow.value.poll_credential,
      label: props.label?.trim() || undefined,
    }, props.admin === true)
    if (r.status === 'created') {
      reset()
      notifySuccess('common.createSuccess')
      emit('created')
    }
    else {
      notifySuccess('provider.oauthPending')
    }
  }
  catch (e) {
    notifyError(e)
  }
}

// SEABORGIUM_V1 D6(令⑥):自动监听 —— 按 envelope.interval 长轮询 complete
// (监听中/成功/过期三态),回调/监听不可达时保留「手动确认完成」兜底
// (completeOAuth);零第二套轮询机制(复用 oauthComplete 端点)。
const listenState = ref<'idle' | 'listening' | 'expired'>('idle')
let pollTimer: ReturnType<typeof setTimeout> | null = null
function stopListen(): void {
  if (pollTimer !== null) { clearTimeout(pollTimer); pollTimer = null }
}
function schedulePoll(): void {
  const iv = flow.value?.interval
  if (!iv || iv <= 0) { listenState.value = 'idle'; return }
  stopListen()
  listenState.value = 'listening'
  // DARMSTADTIUM D9:异步轮询入 setTimeout 需 void 包装(no-misused-promises)
  pollTimer = setTimeout(() => void pollTick(), Math.max(1, iv) * 1000)
}
async function pollTick(): Promise<void> {
  if (!flow.value?.flow_id || !props.instanceUid) { stopListen(); listenState.value = 'idle'; return }
  try {
    const r = await providerInstancesApi.oauthComplete(props.instanceUid, {
      flow_id: flow.value.flow_id,
      poll_credential: flow.value.poll_credential,
      label: props.label?.trim() || undefined,
    }, props.admin === true)
    if (r.status === 'created') {
      stopListen()
      listenState.value = 'idle'
      reset()
      notifySuccess('common.createSuccess')
      emit('created')
    }
    else if (flow.value?.expires_at && Date.now() / 1000 >= flow.value.expires_at) {
      stopListen()
      listenState.value = 'expired'
    }
    else {
      schedulePoll()
    }
  }
  catch (e) {
    // 监听不可达/异常 ⇒ 停自动监听,保留手动确认兜底(fail-safe,不虚报成功)
    stopListen()
    listenState.value = 'expired'
    notifyError(e)
  }
}

/** 复位 = 清流态/输入(宿主换实例或关对话框时同律,与旧页内 watch 等价)。 */
function reset(): void {
  stopListen()
  listenState.value = 'idle'
  flow.value = null
  pasteCode.value = ''
  smsPhone.value = ''
  smsCode.value = ''
  smsCountdown.stop()
  smsCooldown.value = 0
}

// S06(G7-T1,Q-S06-4):QR 主位默认显示 —— 面板激活(对话框开)且声明 qr 流时
// 自动发起一次扫码流;每次打开/换实例至多一次,失败静默回落手动按钮。
const qrAutoTried = ref(false)
function maybeAutoStartQr(): void {
  if (qrAutoTried.value || !hasQrFlow.value || flow.value) return
  qrAutoTried.value = true
  void startQr(true)
}

watch(() => props.instanceUid, () => {
  reset()
  qrAutoTried.value = false
  maybeAutoStartQr()
})
watch(() => props.active, (open) => {
  if (!open) {
    reset()
    qrAutoTried.value = false
    return
  }
  maybeAutoStartQr()
})
onBeforeUnmount(() => stopListen())
</script>

<template>
  <div class="flex flex-col gap-3">
    <!-- S06(G7-T1,令⑩):步骤一「扫码或点击按钮前往授权」—— QR 主位默认显示
         (Q-S06-4 自动发起一次),跳转按钮为辅;SMS 发码与 captcha 提示同属本步;
         自动监听三态并行保留。 -->
    <section class="flex flex-col gap-2" data-testid="credential-step-authorize">
      <div class="flex items-center gap-2">
        <Badge variant="secondary" class="size-5 shrink-0 rounded-full p-0">1</Badge>
        <span class="text-sm font-medium">{{ t('provider.oauthStepAuthorize') }}</span>
      </div>
      <div v-if="hasAuthorizationFlow || hasQrFlow" class="flex flex-wrap gap-2">
        <Button v-if="hasAuthorizationFlow" type="button" variant="outline" data-testid="credential-oauth-start" @click="startOAuth">
          {{ t('provider.oauthStart') }}
        </Button>
        <Button v-if="hasQrFlow" type="button" variant="outline" data-testid="credential-qr-start" @click="startQr()">
          {{ t('provider.oauthStartQr') }}
        </Button>
      </div>
      <Field v-if="hasSmsFlow">
        <FieldLabel for="pc-sms-phone">{{ t('provider.smsPhone') }}</FieldLabel>
        <!-- S06(G7-T2,令⑩):发码按钮 = 输入框内 trailing 图标钮(官方 InputGroup
             组合件,PlaygroundPage 同范式)+ 60s 冷却 + aria-label/Tooltip(图标钮律)。 -->
        <InputGroup>
          <Input id="pc-sms-phone" v-model="smsPhone" autocomplete="off" />
          <InputGroupAddon align="inline-end">
            <AppTooltip :label="t('provider.oauthStartSms')">
              <InputGroupButton
                size="icon-xs"
                :disabled="smsCooldown > 0 || !smsPhone.trim()"
                :aria-label="t('provider.oauthStartSms')"
                data-testid="credential-sms-start"
                @click="startSms"
              >
                <MorphIcon :icon="SendHorizontal" reducedMotion="user" />
              </InputGroupButton>
            </AppTooltip>
          </InputGroupAddon>
        </InputGroup>
        <Field v-if="smsPasswordRequired">
          <FieldLabel for="pc-sms-password">{{ t('provider.smsPassword') }}</FieldLabel>
          <PasswordInput
            id="pc-sms-password"
            v-model="smsPassword"
            autocomplete="current-password"
            data-testid="credential-sms-password"
          />
          <FieldDescription>{{ t('provider.smsPasswordReference') }}</FieldDescription>
        </Field>
        <FieldDescription v-if="smsCooldown > 0" data-testid="credential-sms-cooldown">
          {{ t('provider.oauthSmsCooldown', { seconds: smsCooldown }) }}
        </FieldDescription>
        <!-- 发码后回填:短信流没有粘贴通道,验证码必须在本面板完成。 -->
        <Field v-if="flow">
          <FieldLabel for="pc-sms-code" required>{{ t('provider.smsCode') }}</FieldLabel>
          <Input
            id="pc-sms-code"
            v-model="smsCode"
            autocomplete="one-time-code"
            inputmode="numeric"
            data-testid="credential-sms-code"
          />
        </Field>
      </Field>
      <!-- LANTHANUM D11(TG01 矩阵 captcha_gated 位):授权前提示 —— 人机验证在原站完成 -->
      <p v-if="captchaGated" data-testid="credential-captcha-hint" class="text-xs text-muted-foreground">
      </p>
      <div v-if="flow" class="flex flex-col gap-2 rounded-md bg-muted p-3 text-xs">
        <!-- 令⑩:QR 主位 —— 居中呈现(FERMIUM D7 图像化;QrCode 单源出码) -->
        <div v-if="flow.qr_content" class="flex justify-center">
          <QrCode
            :value="flow.qr_content"
            :alt="t('provider.oauthStartQr')"
            class="h-40 w-40"
            data-testid="credential-qr-image"
          />
        </div>
        <p v-if="flow.url" class="break-all">{{ flow.url }}</p>
        <p v-if="flow.verification_url" class="break-all">{{ flow.verification_url }}</p>
        <p v-if="flow.user_code" class="font-mono break-all">{{ flow.user_code }}</p>
        <p v-if="flow.phone_hint">{{ flow.phone_hint }}</p>
        <!-- SEABORGIUM_V1 D6(令⑥):自动监听状态指示(监听中/需手动确认) -->
        <p
          v-if="listenState === 'listening'"
          data-testid="credential-listen-status"
          class="text-muted-foreground"
        >
          {{ t('provider.oauthListening') }}
        </p>
        <p
          v-else-if="listenState === 'expired'"
          data-testid="credential-listen-expired"
          class="text-warning-foreground"
        >
          {{ t('provider.oauthManualConfirm') }}
        </p>
        <!-- 手动确认兜底:自动监听不可达/停用时仍可手动完成 -->
        <Button
          v-if="!pasteEnabled"
          type="button"
          data-testid="credential-oauth-complete"
          @click="completeOAuth"
        >
          {{ t('provider.oauthManualConfirm') }}
        </Button>
      </div>
    </section>
    <!-- S06(G7-T1,令⑩):步骤二「复制完整回跳 URL 键入输入框完成」—— 粘贴通道升
         步骤二主路径(LANTHANUM D11:direct_token 主路径 / 授权码兜底;complete.code
         收整段回跳 URL 或裸令牌);发起授权后呈现,自动监听落地仍先行。 -->
    <section v-if="pasteEnabled && flow" class="flex flex-col gap-2" data-testid="credential-step-paste">
      <div class="flex items-center gap-2">
        <Badge variant="secondary" class="size-5 shrink-0 rounded-full p-0">2</Badge>
        <span class="text-sm font-medium">{{ t('provider.oauthStepPaste') }}</span>
      </div>
      <Field>
        <FieldLabel for="credential-oauth-paste">{{ t('provider.oauthPasteLabel') }}</FieldLabel>
        <div class="flex gap-2">
          <Input
            id="credential-oauth-paste"
            v-model="pasteCode"
            class="font-mono text-xs"
            autocomplete="off"
            data-testid="credential-oauth-paste"
          />
          <Button
            type="button"
            variant="outline"
            :disabled="!pasteCode.trim()"
            data-testid="credential-oauth-paste-submit"
            @click="completeWithPaste"
          >
            {{ t('provider.oauthManualConfirm') }}
          </Button>
        </div>
        <p data-testid="credential-oauth-paste-limit" class="text-xs text-warning-foreground">
          {{ t('provider.oauthPasteLimit') }}
        </p>
      </Field>
    </section>
  </div>
</template>
