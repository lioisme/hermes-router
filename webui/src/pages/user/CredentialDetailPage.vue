<script setup lang="ts">
/**
 * RADON_V1 D9:凭证详情(三用户页之三)。
 *
 * 归属校验在服务端(跨属主 404);本页呈现单凭证的概览/额度/指标/安全与操作。
 *
 * **UNTRIENNIUM_V1 T7(令③,2026-11-20)详情界面重做**;
 * **T6(2026-12-14 令⑥):与「用量总览」同范式** —— 一板块一卡、内容常驻 +
 * 板块 LoadingOverlay、指标区走 StatCards 工厂件数据构造、骨架仅首载
 * 且与真实卡同数。四区 = 概览(提供商/驱动/凭证类型/掩码/校验/过期/
 * 容量)→ 额度(Progress 进度条,`query_balance` 端点自证;409 = 驱动
 * 无腿安静隐藏,已收口 UNTRIOCTIUM O-102)→ 指标(StatCards 八卡)→
 * 安全区 + 操作(掩码 + 按需明文弹层 + OAuth 续期态 + 验证/改名/删除);
 * credential_schema 附加字段随概览回显。
 * * 词面:「凭证类型」(令④);安全呈现纪律 = CREDENTIAL_SECURITY_MATRIX §7
 *   (列表恒掩码,明文只坐 KeyPlaintextDialog 按需弹层,关闭即摘除)。
 */
import { computed, onMounted, ref } from 'vue'
import { Eye, Gift, KeyRound, Pencil, RefreshCw, ShieldCheck, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { useRoute, useRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ChannelBalanceDto, CredentialMetrics, ProviderInstanceUserView } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { CapacityStatus, CardSkeleton, DriverIcon, KeyPlaintextDialog, KvRow, LoadingOverlay, PageHeader, StatCards, TooltipIconButton, type StatItem } from '@/lib/components'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle, EmptyContent } from '@/components/ui/empty'
import { EMPTY_VALUE, formatEpochSeconds, formatLatency, formatPercent } from '@/lib/format'
import { formatNumber, formatUsd } from '@/lib/money'
import { notifyError, notifySuccess } from '@/lib/notify'
import { mintTracelessAliyunCaptcha } from '@/lib/aliyun-captcha'
import { credentialAcquisitionLabel } from '@/lib/domain/credentialAcquisition'
import { useConfirm } from '@/composables/useConfirm'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Progress } from '@/components/ui/progress'
import { Skeleton } from '@/components/ui/skeleton'

const route = useRoute()
const router = useRouter()
const { ask } = useConfirm()
// DUBNIUM_V1 D4:路由参数即专业 ID(crd_<uuidv7>;零 Number 化)。
const credentialId = String(route.params.id)
const credentialHandle = useAsyncData(() => providerInstancesApi.credential(credentialId), {
  queryKey: ['radon-credential', credentialId],
  refetchInterval: 5000,
})
const metricsHandle = useAsyncData(() => providerInstancesApi.credentialMetrics(credentialId), {
  queryKey: ['radon-credential-metrics', credentialId],
})
const credential = computed(() => credentialHandle.data.value)
const metrics = computed<CredentialMetrics | null>(() => metricsHandle.data.value?.metrics ?? null)
// WO-118 令③:凭证呈现实例的驱动图标(实例注册表与列表页同 queryKey 缓存共享)。
const instancesHandle = useAsyncData(() => providerInstancesApi.userInstances(), {
  queryKey: ['radium-user-providers'],
})
const instanceIcon = computed(() => {
  const id = credential.value?.instance_id
  if (!id) return null
  const list = (instancesHandle.data.value ?? []) as ProviderInstanceUserView[]
  return list.find(i => i.id === id)?.icon_key ?? null
})
const secret = ref<string | null>(null)
// DARMSTADIUM Q-1(业主拍板):明文只坐按需弹层(KeyPlaintextDialog 单载体),
// 关闭即离态(摘除)—— 禁裸 pre 页面驻留形态
const secretOpen = ref(false)
const busy = ref(false)

// ── UNTRIENNIUM_V1 T7:额度区(O-102 收口)────────────────────────────────
// 能力位判据不在前端猜(用户面无 /admin/provider-drivers 面):直接调
// THORIUM D9 本人余额端点,409 `balance_unsupported` = 驱动无额度腿 ⇒ 安静
// 隐藏(诚实纪律 V192:不渲染空壳);其余错误显式呈现。
const balance = ref<ChannelBalanceDto | null>(null)
const balanceState = ref<'loading' | 'ok' | 'hidden' | 'error'>('loading')
const balancePct = computed(() => {
  const b = balance.value
  if (!b?.total) return null
  const total = Number(b.total)
  const remaining = Number(b.balance)
  if (!Number.isFinite(total) || !Number.isFinite(remaining) || total <= 0) return null
  return Math.min(100, Math.max(0, Math.round(((total - remaining) / total) * 100)))
})
async function loadBalance() {
  balanceState.value = 'loading'
  try {
    balance.value = await providerInstancesApi.myCredentialBalance(credentialId)
    balanceState.value = 'ok'
  }
  catch (e) {
    balanceState.value = (e as { status?: number })?.status === 409 ? 'hidden' : 'error'
  }
}
onMounted(loadBalance)

// ── UNQUADNILIUM_V1 令②:领取额度(能力位 = 余额响应 claimable 单源,禁按
// 驱动 id 特判;结果 = 成功/已领过双态吐司 + 额度区原位刷新)。
// 令④追补:领取前取上游风控配置 —— 要验证码则弹官方滑块窗口(用户解,
// 一次性验证串随领取上送);不要码则直接领取,由上游判。
const claiming = ref(false)
async function claimQuota() {
  claiming.value = true
  try {
    const config = await providerInstancesApi.myCredentialClaimCaptchaConfig(credentialId)
    const claim = (captcha_verify_param?: string) =>
      providerInstancesApi.myCredentialClaim(credentialId, { captcha_verify_param, captcha_region: config.region })
    if (config.enabled) {
      // 主路:静默铸造(无痕验证;不弹滑块、不需要用户操作)—— 滑块回调给的
      // 裸 JSON 上游拒收(3007,真机双实证);无痕 success 才给上游认的串。
      // 铸造失败 ⇒ 降级为官方滑块流程(用户拖一次)。
      try {
        const verifyParam = await mintTracelessAliyunCaptcha({ region: config.region, prefix: config.prefix, sceneId: config.sceneId })
        const r = await claim(verifyParam)
        if (r.claimed) notifySuccess('provider.claimQuotaDone')
        else notifySuccess('provider.claimQuotaAlready')
      }
      catch (mintError) {
        // 铸造失败 = 如实吐司(禁降级到必然 3007 的滑块路径:滑块回调给的
        // 裸 JSON 上游拒收,真机双实证)。
        notifyError(mintError)
      }
    }
    else {
      const r = await claim()
      if (r.claimed) notifySuccess('provider.claimQuotaDone')
      else notifySuccess('provider.claimQuotaAlready')
    }
    void loadBalance()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    claiming.value = false
  }
}

async function reveal() {
  busy.value = true
  secretOpen.value = true
  try {
    const r = await providerInstancesApi.revealCredential(credentialId)
    secret.value = r.secret
  }
  catch (e) {
    notifyError(e)
    secretOpen.value = false
  }
  finally {
    busy.value = false
  }
}

async function validate() {
  busy.value = true
  try {
    await providerInstancesApi.validateCredential(credentialId)
    notifySuccess('provider.validateOk')
    await credentialHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

async function refreshOAuth() {
  busy.value = true
  try {
    await providerInstancesApi.oauthRefresh(credentialId)
    notifySuccess('provider.refreshOk')
    await loadBalance()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

// ── UNTRIENNIUM_V1 T7:改名 / 删除(与列表页行操作同径;PATCH/DELETE 已就绪)──
const renameOpen = ref(false)
const renameLabel = ref('')
function openRename() {
  renameLabel.value = credential.value?.label ?? ''
  renameOpen.value = true
}
async function submitRename() {
  const next = renameLabel.value.trim()
  try {
    await providerInstancesApi.updateCredential(credentialId, { label: next })
    notifySuccess('common.updateSuccess')
    renameOpen.value = false
    await credentialHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
}

async function removeCredential() {
  const ok = await ask({
    title: t('provider.deleteCredentialTitle'),
    body: t('provider.deleteCredentialBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await providerInstancesApi.removeCredential(credentialId)
    notifySuccess('common.deleteSuccess')
    void router.push('/credentials')
  }
  catch (e) {
    notifyError(e)
  }
}

/** OAuth 铸造行(auth_method 恒泛词 `oauth`,NIHONIUM D2)才有续期腿。 */
const oauthMinted = computed(() => credential.value?.auth_method === 'oauth')

// T6:指标走 StatCards 数据构造(与用量总览 KPI 同工厂件);last_error_code
// 作 hint 呈现于成功率卡,无独立整行瓦片(总览同口径:注记入浮层)。
const metricsItems = computed<StatItem[]>(() => {
  const m = metrics.value
  const v = (f: (m: CredentialMetrics) => string): string => (m ? f(m) : EMPTY_VALUE)
  return [
    { label: t('provider.calls'), value: v(x => formatNumber(x.calls)) },
    {
      label: t('provider.successRate'), value: v(x => formatPercent(x.success_rate)),
      hint: m?.last_error_code ? t('provider.lastError') + ': ' + m.last_error_code : undefined,
    },
    { label: t('provider.tokens'), value: v(x => formatNumber(x.total_tokens)) },
    { label: t('provider.cost'), value: v(x => formatUsd(x.cost_micros / 1_000_000)) },
    { label: t('provider.latencyP50'), value: v(x => formatLatency(x.latency_p50_ms)) },
    { label: t('provider.latencyP95'), value: v(x => formatLatency(x.latency_p95_ms)) },
    { label: t('provider.ttftP95'), value: v(x => formatLatency(x.ttft_p95_ms)) },
    { label: t('provider.lastUsed'), value: v(x => formatEpochSeconds(x.last_used_at)) },
  ]
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="credential?.label ?? t('provider.credentialDetail')"
      :subtitle="credential?.instance_display_name"
      :loading="credentialHandle.loading.value"
      back-to="/credentials"
    />

    <!-- T6:首载骨架与真实四卡同数(概览/额度/指标/安全);错误相走中性空态+重试 -->
    <div v-if="credentialHandle.phase.value === 'loading'" class="grid gap-6 md:grid-cols-2">
      <CardSkeleton v-for="i in 4" :key="i" :rows="3" />
    </div>
    <Empty v-else-if="credentialHandle.phase.value === 'error'" class="py-10">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
      </EmptyHeader>
      <EmptyContent>
        <Button variant="ghost" size="sm" data-testid="credential-retry" @click="credentialHandle.run">
          {{ t('common.retry') }}
        </Button>
      </EmptyContent>
    </Empty>
    <template v-else-if="credential">
      <!-- 概览:身份/类型/状态/容量;T6:内容常驻,刷新 overlay -->
      <Card class="relative">
        <CardHeader>
          <CardTitle class="flex items-center gap-2 text-base">
            <MorphIcon :icon="KeyRound" reducedMotion="user" class="size-4" />
            {{ t('provider.credentialDetail') }}
            <Badge :variant="credential.is_active ? 'secondary' : 'outline'">
              {{ credential.is_active ? t('provider.active') : t('status.inactive') }}
            </Badge>
          </CardTitle>
        </CardHeader>
        <CardContent class="grid gap-4 text-sm sm:grid-cols-2">
          <KvRow :label="t('provider.providerFilter')">
            <!-- WO-118 令③:凭证 = 实例的驱动图标 + 实例名 -->
            <span class="inline-flex items-center gap-2">
              <DriverIcon :icon-key="instanceIcon" :label="credential.instance_display_name" size="size-4" />
              {{ credential.instance_display_name }}
            </span>
          </KvRow>
          <KvRow :label="t('provider.driver')">{{ credential.driver_name }}</KvRow>
          <KvRow :label="t('provider.credentialType')">{{ credentialAcquisitionLabel(credential.auth_method) }}</KvRow>
          <KvRow :label="t('provider.keyHintLabel')"><span class="font-mono break-all">{{ credential.key_hint || EMPTY_VALUE }}</span></KvRow>
          <KvRow :label="t('provider.accountKey')">{{ credential.account_key || EMPTY_VALUE }}</KvRow>
          <KvRow :label="t('provider.validatedAt')">{{ formatEpochSeconds(credential.validated_at) }}</KvRow>
          <KvRow :label="t('provider.expiresAt')">{{ formatEpochSeconds(credential.expires_at) }}</KvRow>
          <CapacityStatus :capacity="credentialHandle.error.value ? undefined : credential.capacity" class="sm:col-span-2" />
        </CardContent>
        <LoadingOverlay :active="credentialHandle.loadedOnce.value && credentialHandle.loading.value" />
      </Card>

      <!-- 额度(令③ 五区之二;O-102 收口):进度条 = used/total,能力位由
           端点自证(409 = 无腿安静隐藏);呈现件与状态机同构管理面。 -->
      <Card v-if="balanceState !== 'hidden'">
        <CardHeader>
          <CardTitle>{{ t('provider.quotaUsage') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <Skeleton v-if="balanceState === 'loading'" class="h-2 w-full" />
          <template v-else-if="balanceState === 'ok' && balance">
            <Progress v-if="balancePct !== null" :model-value="balancePct" class="h-2" data-testid="credential-quota-bar" />
            <p class="mt-2 font-mono text-xs text-muted-foreground">
              {{ balance.balance }} / {{ balance.total ?? EMPTY_VALUE }} {{ balance.currency }}
              <template v-if="balancePct !== null">（{{ balancePct }}%）</template>
            </p>
            <!-- UNQUADNILIUM_V1 令②:领取额度(能力位 = balance.claimable 单源) -->
            <div
              v-if="balance.claimable"
              class="mt-3"
            >
              <Button
                size="sm"
                variant="outline"
                :disabled="claiming"
                data-testid="credential-claim"
                @click="claimQuota"
              >
                <MorphIcon :icon="Gift" reducedMotion="user" data-icon="inline-start" />
                {{ t('provider.claimQuota') }}
              </Button>
            </div>
          </template>
          <p v-else class="text-xs text-muted-foreground">{{ t('provider.quotaFetchFailed') }}</p>
        </CardContent>
      </Card>

      <!-- 指标(T6:StatCards 工厂件;骨架仅首载,刷新 overlay 常驻) -->
      <Card>
        <CardHeader>
          <CardTitle>{{ t('provider.metrics') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <div class="relative">
            <Empty v-if="metricsHandle.phase.value === 'error' && !metrics" class="py-6">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
                </EmptyMedia>
                <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
              </EmptyHeader>
              <EmptyContent>
                <Button variant="ghost" size="sm" data-testid="credential-metrics-retry" @click="metricsHandle.run">
                  {{ t('common.retry') }}
                </Button>
              </EmptyContent>
            </Empty>
            <StatCards
              v-else
              :items="metricsItems"
              :loading="metricsHandle.phase.value === 'loading'"
              :skeleton-count="metricsItems.length"
              :columns="5"
            />
            <LoadingOverlay :active="metricsHandle.loadedOnce.value && metricsHandle.loading.value" />
          </div>
        </CardContent>
      </Card>

      <!-- 安全区 + 操作(令③ 五区之四/五)。
           URANIUM D1(令①):凭据操作行入卡。LANTHANUM D6(TG11,Q-7):动作
           图标化 + AppTooltip + aria-label 双保险;SEABORGIUM D10「独立刷新
           移除」语义不变(指标随动作联动更新)。令③:增改名/删除(与列表行
           操作同径),详情页自足。 -->
      <Card>
        <CardContent class="flex flex-wrap items-center gap-1 py-3">
          <!-- UNQUADUNIUM_V1 令②:动作钮统一 TooltipIconButton(1px 焦点环,
               鼠标点击无 3px 粗环/选中框;触屏点击只执行动作)。 -->
          <TooltipIconButton
            :label="t('provider.validate')"
            :icon="ShieldCheck"
            :disabled="busy"
            @click="validate"
          />
          <TooltipIconButton
            :label="t('provider.reveal')"
            :icon="Eye"
            :disabled="busy"
            @click="reveal"
          />
          <TooltipIconButton
            v-if="oauthMinted"
            :label="t('provider.refreshOAuth')"
            :icon="RefreshCw"
            :disabled="busy"
            @click="refreshOAuth"
          />
          <TooltipIconButton
            :label="t('common.rename')"
            :icon="Pencil"
            @click="openRename"
          />
          <TooltipIconButton
            :label="t('common.delete')"
            :icon="Trash2"
            class="text-destructive"
            @click="removeCredential"
          />
        </CardContent>
      </Card>
    </template>

    <!-- DARMSTADIUM Q-1(业主拍板):reveal 明文弹层 = KeyPlaintextDialog 单载体
         (呈现/复制分离 + 关闭即离态明文摘除;原裸 pre 页面驻留形态退役) -->
    <KeyPlaintextDialog
      :open="secretOpen"
      :title="t('provider.revealTitle')"
      :value="secret"
      :loading="busy"
      @update:open="(v: boolean) => { secretOpen = v; if (!v) secret = null }"
    />

    <!-- 重命名(与列表页 SEABORGIUM D9 对话框同构;PATCH updateCredential{ label }) -->
    <Dialog :open="renameOpen" @update:open="(v: boolean) => (renameOpen = v)">
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{{ t('common.rename') }}</DialogTitle>
        </DialogHeader>
        <form @submit.prevent="submitRename">
          <Input
            v-model="renameLabel"
            maxlength="128"
            data-testid="credential-rename-input"
            :aria-label="t('provider.label')"
          />
          <DialogFooter class="mt-6">
            <Button
              type="button"
              variant="outline"
              @click="renameOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              data-testid="credential-rename-submit"
            >
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
