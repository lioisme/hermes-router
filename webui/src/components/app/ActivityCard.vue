<script setup lang="ts">
/**
 * Activity card: the activity center tile and the bottom-left dock share this
 * standard card. Requirements are summarised as progress; the full task list
 * lives behind the "view tasks" button + dialog, so cards keep a constant
 * height regardless of task count (2026-12-15 owner rule 6). `activity.popup`
 * still drives dock visibility in the parent.
 */
import { computed } from 'vue'
import { Gift, KeyRound, ListChecks } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Progress } from '@/components/ui/progress'
import TruncatedText from './TruncatedText.vue'
import { formatNumber, formatUsd } from '@/lib/money'
import type { GiftDto, RewardActivityDto } from '@/api'

const props = withDefaults(defineProps<{
  activity: RewardActivityDto
  variant?: 'dock' | 'tile'
  /** Global single-flight: while another claim runs this card only renders. */
  disabled?: boolean
  /** Dock keeps a compact face; the page owns the task dialog. */
  showTasks?: boolean
}>(), {
  variant: 'tile',
  disabled: false,
  showTasks: true,
})

const emit = defineEmits<{
  (e: 'claim'): void
  (e: 'reauth'): void
  (e: 'view-tasks'): void
}>()

const title = computed(() =>
  props.activity.title || gifts.value[0]?.title || props.activity.code)

const gifts = computed<GiftDto[]>(() => {
  if (props.activity.gifts?.length) return props.activity.gifts
  return props.activity.gift ? [props.activity.gift] : []
})
const primaryGift = computed(() => gifts.value[0])
const primaryIsBalance = computed(() => primaryGift.value?.kind === 'balance')
const primaryIsTokens = computed(() => primaryGift.value?.kind === 'tokens')

const giftValue = computed(() => {
  const gift = primaryGift.value
  if (!gift) return '—'
  if (primaryIsBalance.value) return formatUsd((gift.amount_micros ?? 0) / 1_000_000)
  if (primaryIsTokens.value) return formatNumber(gift.tokens ?? 0)
  return t('marketing.kindSubscriptionSoon')
})

const giftTitles = computed(() => gifts.value.map(g => g.title).filter(Boolean).join('、'))
const giftedModels = computed(() =>
  gifts.value.length === 1 ? (primaryGift.value?.models ?? []).map(m => m.name).join(', ') : '',
)

const claimable = computed(() => props.activity.claimable && !props.activity.claimed)
const unmetTasks = computed(() => props.activity.tasks.filter(x => !x.passed))
/** Claim-time verification (e.g. GitHub star): offer re-authorization here too. */
const needsBindingToken = computed(() => props.activity.tasks.some(x => x.action === 'binding_token'))

/** Badge states never claim availability before tasks are met. */
const statusText = computed(() => {
  if (props.activity.claimed) return t('rewards.claimed')
  if (props.activity.claimable) return t('rewards.claimable')
  if (unmetTasks.value.length) return t('rewards.taskUnmet')
  return t('rewards.unavailable')
})

function validDays(): string {
  const days = primaryGift.value?.valid_days ?? 0
  return days > 0
    ? t('rewards.rewardDays', { days: String(days) })
    : t('rewards.rewardNoExpiry')
}

const progressPct = computed(() => {
  const target = props.activity.progress.target ?? 0
  if (target <= 0) return 0
  return Math.min(100, Math.round((props.activity.progress.current / target) * 100))
})

function activate(): void {
  if (!claimable.value || props.disabled) return
  emit('claim')
}
</script>

<template>
  <Card
    class="flex h-full flex-col"
    :class="variant === 'dock' ? 'w-full max-w-80' : undefined"
    data-testid="activity-card"
  >
    <CardHeader class="pb-3">
      <CardTitle class="flex min-w-0 items-center gap-2">
        <span
          class="inline-flex size-7 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground"
          aria-hidden="true"
        >
          <MorphIcon :icon="Gift" reducedMotion="user" class="size-4" />
        </span>
        <TruncatedText :text="title" class="min-w-0 flex-1 font-semibold" />
        <Badge
          v-if="activity.claimed || !claimable"
          variant="secondary"
          class="ml-auto shrink-0"
          data-testid="activity-status"
        >
          {{ statusText }}
        </Badge>
      </CardTitle>
    </CardHeader>
    <CardContent class="flex flex-1 flex-col gap-3">
      <div class="flex items-baseline gap-2">
        <span class="text-2xl font-semibold tabular-nums">{{ giftValue }}</span>
        <span v-if="primaryIsTokens" class="text-xs tracking-wide text-muted-foreground uppercase">Tokens</span>
        <Badge v-if="gifts.length > 1" variant="outline" class="text-2xs">
          {{ t('rewards.giftCount', { n: gifts.length }) }}
        </Badge>
      </div>

      <div class="flex flex-col gap-1 text-xs text-muted-foreground">
        <div class="flex min-w-0 gap-2">
          <TruncatedText
            :text="giftTitles || t('marketing.unnamedGift')"
            class="min-w-0 flex-1 font-medium text-foreground"
          />
          <span v-if="gifts.length === 1" class="shrink-0">{{ validDays() }}</span>
        </div>
        <div v-if="giftedModels" class="flex min-w-0 gap-2">
          <span class="shrink-0 font-medium text-foreground">{{ t('marketing.colModels') }}</span>
          <TruncatedText :text="giftedModels" class="min-w-0 flex-1" />
        </div>
      </div>

      <div class="text-xs text-muted-foreground">
        {{ t('rewards.taskProgress', { done: String(activity.progress.current), total: String(activity.progress.target ?? 0) }) }}
        <template v-if="activity.daily_limit"> · {{ t('rewards.dailyProgress', { used: String(activity.claimed_today), limit: activity.daily_limit }) }}</template>
        <template v-if="activity.verification_required && !activity.claimed"> · {{ t('rewards.verifyOnClaim') }}</template>
      </div>
      <Progress :model-value="progressPct" class="h-1.5" />

      <div class="mt-auto flex flex-wrap items-center justify-end gap-2 pt-1">
        <Button
          v-if="showTasks && activity.tasks.length"
          variant="ghost"
          size="sm"
          data-testid="activity-tasks-open"
          @click="emit('view-tasks')"
        >
          <MorphIcon :icon="ListChecks" reducedMotion="user" data-icon="inline-start" />
          {{ t('rewards.viewTasks', { n: activity.tasks.length }) }}
        </Button>
        <Button
          v-if="needsBindingToken && !activity.claimed"
          variant="ghost"
          size="sm"
          :disabled="disabled"
          data-testid="activity-reauth"
          @click="emit('reauth')"
        >
          <MorphIcon :icon="KeyRound" reducedMotion="user" data-icon="inline-start" />
          {{ t('rewards.reauthGithub') }}
        </Button>
        <Button
          size="sm"
          :disabled="!claimable || disabled"
          data-testid="activity-claim"
          @click="activate"
        >
          {{ activity.claimed ? t('rewards.claimed') : t('rewards.claim') }}
        </Button>
      </div>
      <span class="sr-only" aria-live="polite">{{ activity.claimed ? t('rewards.claimed') : '' }}</span>
    </CardContent>
  </Card>
</template>
