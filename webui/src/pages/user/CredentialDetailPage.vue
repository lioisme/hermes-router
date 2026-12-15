<script setup lang="ts">
/**
 * 凭证详情(2026-12-15 令⑦):与「用量总览」同版式。
 *
 * 页序 = PageHeader(状态 meta + 操作)→ 页级 6 卡 KPI(columns=3)→
 * 凭证信息卡 → 额度卡;骨架与真实布局同构,数字统一走共享格式化。
 * 归属校验在服务端(跨属主 404);明文只坐 KeyPlaintextDialog 按需弹层。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { Eye, Gift, Pencil, RefreshCw, ShieldCheck, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { useRoute, useRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ChannelBalanceDto, CredentialMetrics, EntityHealthDto, ProviderInstanceUserView } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import {
  CapacityStatus,
  CardSkeleton,
  DriverIcon,
  HealthBadge,
  KeyPlaintextDialog,
  KvRow,
  LoadingOverlay,
  PageHeader,
  StatCards,
  type StatItem,
} from '@/lib/components'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { EMPTY_VALUE, formatEpochSeconds, formatLatency, formatPercent } from '@/lib/format'
import { formatNumber, formatUsd } from '@/lib/money'
import { notifyError, notifySuccess } from '@/lib/notify'
import { mintTracelessAliyunCaptcha } from '@/lib/aliyun-captcha'
import { credentialAcquisitionLabel } from '@/lib/domain/credentialAcquisition'
import { useConfirm } from '@/composables/useConfirm'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Progress } from '@/components/ui/progress'
import { Skeleton } from '@/components/ui/skeleton'

const route = useRoute()
const router = useRouter()
const { ask } = useConfirm()
const credentialId = computed(() => String(route.params.id))
const credentialHandle = useAsyncData(() => providerInstancesApi.credential(credentialId.value), {
  queryKey: ['radon-credential', credentialId.value],
  refetchInterval: 5000,
})
const metricsHandle = useAsyncData(() => providerInstancesApi.credentialMetrics(credentialId.value), {
  queryKey: ['radon-credential-metrics', credentialId.value],
})
const credential = computed(() => credentialHandle.data.value)
const metrics = computed<CredentialMetrics | null>(() => metricsHandle.data.value?.metrics ?? null)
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
const secretOpen = ref(false)
const busy = ref(false)

// ── 额度区(O-102 收口):409 = 驱动无额度腿,安静隐藏;其余错误显式呈现。 ──
const balance = ref<ChannelBalanceDto | null>(null)
const balanceState = ref<'loading' | 'ok' | 'hidden' | 'error'>('loading')
const usedRatio = computed(() => {
  const b = balance.value
  if (!b?.total) return null
  const total = Number(b.total)
  const remaining = Number(b.balance)
  if (!Number.isFinite(total) || !Number.isFinite(remaining) || total <= 0) return null
  return Math.min(1, Math.max(0, (total - remaining) / total))
})
async function loadBalance() {
  balanceState.value = 'loading'
  try {
    balance.value = await providerInstancesApi.myCredentialBalance(credentialId.value)
    balanceState.value = 'ok'
  }
  catch (e) {
    balanceState.value = (e as { status?: number })?.status === 409 ? 'hidden' : 'error'
  }
}
onMounted(loadBalance)
watch(credentialId, () => {
  void credentialHandle.run()
  void metricsHandle.run()
  void loadBalance()
})

const claiming = ref(false)
async function claimQuota() {
  claiming.value = true
  try {
    const config = await providerInstancesApi.myCredentialClaimCaptchaConfig(credentialId.value)
    const claim = (captcha_verify_param?: string) =>
      providerInstancesApi.myCredentialClaim(credentialId.value, { captcha_verify_param, captcha_region: config.region })
    if (config.enabled) {
      try {
        const verifyParam = await mintTracelessAliyunCaptcha({ region: config.region, prefix: config.prefix, sceneId: config.sceneId })
        const r = await claim(verifyParam)
        if (r.claimed) notifySuccess('provider.claimQuotaDone')
        else notifySuccess('provider.claimQuotaAlready')
      }
      catch (mintError) {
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
    const r = await providerInstancesApi.revealCredential(credentialId.value)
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
    await providerInstancesApi.validateCredential(credentialId.value)
    notifySuccess('provider.validateOk')
    await Promise.all([credentialHandle.run(), metricsHandle.run()])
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
    await providerInstancesApi.oauthRefresh(credentialId.value)
    notifySuccess('provider.refreshOk')
    await Promise.all([credentialHandle.run(), metricsHandle.run()])
    await loadBalance()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

const renameOpen = ref(false)
const renameLabel = ref('')
function openRename() {
  renameLabel.value = credential.value?.label ?? ''
  renameOpen.value = true
}
async function submitRename() {
  const next = renameLabel.value.trim()
  try {
    await providerInstancesApi.updateCredential(credentialId.value, { label: next })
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
    await providerInstancesApi.removeCredential(credentialId.value)
    notifySuccess('common.deleteSuccess')
    void router.push('/credentials')
  }
  catch (e) {
    notifyError(e)
  }
}

const oauthMinted = computed(() => credential.value?.auth_method === 'oauth')

function healthLabel(h?: EntityHealthDto): string {
  switch (h?.state) {
    case 'cooling': return t('health.cooling')
    case 'open': return t('health.open')
    case 'retired': return t('health.retired')
    default: return t('health.active')
  }
}

// 6 卡与用量总览同节奏(columns=3);P50/TTFT/Prompt/Cached 进 hint。
const metricsItems = computed<StatItem[]>(() => {
  const m = metrics.value
  const v = (f: (m: CredentialMetrics) => string): string => (m ? f(m) : EMPTY_VALUE)
  return [
    { label: t('provider.calls'), value: v(x => formatNumber(x.calls)) },
    {
      label: t('provider.successRate'),
      value: v(x => formatPercent(x.success_rate)),
      hint: m?.last_error_code ? t('provider.lastError') + ': ' + m.last_error_code : undefined,
    },
    {
      label: t('provider.tokens'),
      value: v(x => formatNumber(x.total_tokens)),
      hint: m
        ? [
            t('adminUsage.hintTokensInput', { n: formatNumber(m.prompt_tokens) }),
            t('adminUsage.hintTokensOutput', { n: formatNumber(m.completion_tokens) }),
            t('adminUsage.hintTokensCached', { n: formatNumber(m.cached_tokens) }),
          ]
        : undefined,
    },
    { label: t('provider.cost'), value: v(x => formatUsd(x.cost_micros / 1_000_000)) },
    {
      label: t('provider.latencyP95'),
      value: v(x => formatLatency(x.latency_p95_ms)),
      hint: m
        ? [
            `${t('provider.latencyP50')}: ${formatLatency(m.latency_p50_ms)}`,
            `${t('provider.ttftP95')}: ${formatLatency(m.ttft_p95_ms)}`,
          ]
        : undefined,
    },
    { label: t('provider.lastUsed'), value: v(x => formatEpochSeconds(x.last_used_at)) },
  ]
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="credential?.label || t('provider.credentialDetail')"
      :subtitle="credential?.instance_display_name"
      :loading="credentialHandle.loading.value"
      back-to="/credentials"
    >
      <template v-if="credential" #meta>
        <HealthBadge
          :state="credential.health?.state ?? 'active'"
          :label="healthLabel(credential.health)"
          :detail="credential.health?.reason ?? ''"
        />
      </template>
      <template v-if="credential" #actions>
        <Button variant="outline" size="sm" :disabled="busy" @click="validate">
          <MorphIcon :icon="ShieldCheck" reducedMotion="user" data-icon="inline-start" />
          {{ t('provider.validate') }}
        </Button>
        <Button variant="outline" size="sm" :disabled="busy" @click="reveal">
          <MorphIcon :icon="Eye" reducedMotion="user" data-icon="inline-start" />
          {{ t('provider.reveal') }}
        </Button>
        <Button v-if="oauthMinted" variant="outline" size="sm" :disabled="busy" @click="refreshOAuth">
          <MorphIcon :icon="RefreshCw" reducedMotion="user" data-icon="inline-start" />
          {{ t('provider.refreshOAuth') }}
        </Button>
        <Button variant="outline" size="sm" @click="openRename">
          <MorphIcon :icon="Pencil" reducedMotion="user" data-icon="inline-start" />
          {{ t('common.rename') }}
        </Button>
        <Button variant="outline" size="sm" class="text-destructive" @click="removeCredential">
          <MorphIcon :icon="Trash2" reducedMotion="user" data-icon="inline-start" />
          {{ t('common.delete') }}
        </Button>
      </template>
    </PageHeader>

    <div v-if="credentialHandle.phase.value === 'loading'" class="flex flex-col gap-6">
      <StatCards :items="[]" loading :skeleton-count="6" :columns="3" />
      <CardSkeleton :rows="4" />
      <CardSkeleton :rows="3" />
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
      <div class="relative">
        <h2 class="sr-only">{{ t('provider.metrics') }}</h2>
        <StatCards
          :items="metricsItems"
          :loading="metricsHandle.phase.value === 'loading'"
          :skeleton-count="metricsItems.length"
          :columns="3"
        />
        <LoadingOverlay :active="metricsHandle.loadedOnce.value && metricsHandle.loading.value" />
      </div>

      <Card class="relative">
        <CardHeader>
          <CardTitle>{{ t('provider.credentialDetail') }}</CardTitle>
        </CardHeader>
        <CardContent class="grid gap-4 text-sm sm:grid-cols-2">
          <KvRow :label="t('provider.providerFilter')">
            <span class="inline-flex items-center gap-2">
              <DriverIcon :icon-key="instanceIcon" :label="credential.instance_display_name" size="size-4" />
              {{ credential.instance_display_name }}
            </span>
          </KvRow>
          <KvRow :label="t('provider.driver')">{{ credential.driver_name }}</KvRow>
          <KvRow :label="t('provider.credentialType')">{{ credentialAcquisitionLabel(credential.auth_method) }}</KvRow>
          <KvRow :label="t('provider.keyHintLabel')"><span class="font-mono break-all">{{ credential.key_hint || EMPTY_VALUE }}</span></KvRow>
          <KvRow :label="t('provider.accountKey')">{{ credential.account_key || EMPTY_VALUE }}</KvRow>
          <KvRow :label="t('provider.visibility')">
            {{ credential.visibility === 'private' ? t('provider.visibilityPrivate') : t('provider.visibilityPublic') }}
          </KvRow>
          <KvRow :label="t('provider.validatedAt')">{{ formatEpochSeconds(credential.validated_at) }}</KvRow>
          <KvRow :label="t('provider.expiresAt')">{{ formatEpochSeconds(credential.expires_at) }}</KvRow>
          <CapacityStatus :capacity="credentialHandle.error.value ? undefined : credential.capacity" class="sm:col-span-2" />
        </CardContent>
        <LoadingOverlay :active="credentialHandle.loadedOnce.value && credentialHandle.loading.value" />
      </Card>

      <Card v-if="balanceState !== 'hidden'">
        <CardHeader>
          <CardTitle>{{ t('provider.quotaUsage') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <Skeleton v-if="balanceState === 'loading'" class="h-2 w-full" />
          <template v-else-if="balanceState === 'ok' && balance">
            <Progress v-if="usedRatio !== null" :model-value="usedRatio * 100" class="h-2" data-testid="credential-quota-bar" />
            <p class="mt-2 font-mono text-xs text-muted-foreground tabular-nums">
              {{ formatNumber(Number(balance.balance)) }} / {{ balance.total ? formatNumber(Number(balance.total)) : EMPTY_VALUE }} {{ balance.currency }}
              <template v-if="usedRatio !== null"> · {{ formatPercent(usedRatio) }}</template>
            </p>
            <div v-if="balance.claimable" class="mt-3">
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
          <div v-else class="flex items-center gap-2">
            <p class="text-xs text-muted-foreground">{{ t('provider.quotaFetchFailed') }}</p>
            <Button variant="ghost" size="sm" @click="loadBalance">{{ t('common.retry') }}</Button>
          </div>
        </CardContent>
      </Card>
    </template>

    <KeyPlaintextDialog
      :open="secretOpen"
      :title="t('provider.revealTitle')"
      :value="secret"
      :loading="busy"
      @update:open="(v: boolean) => { secretOpen = v; if (!v) secret = null }"
    />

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
            <Button type="button" variant="outline" @click="renameOpen = false">
              {{ t('common.cancel') }}
            </Button>
            <Button type="submit" data-testid="credential-rename-submit">
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
