<script setup lang="ts">
/**
 * Activity card: the activity center tile and the bottom-left dock share this
 * standard card. Requirements render inline (no dialog, no "popup" badge);
 * `activity.popup` still drives dock visibility in the parent.
 */
import { computed } from 'vue'
import { Gift, KeyRound } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Progress } from '@/components/ui/progress'
import MarketingConditionSummary from './MarketingConditionSummary.vue'
import { formatNumber, formatUsd } from '@/lib/money'
import type { RewardActivityDto } from '@/api'

const props = withDefaults(defineProps<{
  activity: RewardActivityDto
  variant?: 'dock' | 'tile'
  /** Global single-flight: while another claim runs this card only renders. */
  disabled?: boolean
}>(), {
  variant: 'tile',
  disabled: false,
})

const emit = defineEmits<{
  (e: 'claim'): void
  (e: 'reauth'): void
}>()

const title = computed(() =>
  props.activity.title || props.activity.gift?.title || props.activity.code)

const gift = computed(() => props.activity.gift)
const isBalance = computed(() => gift.value?.kind === 'balance')
const isTokens = computed(() => gift.value?.kind === 'tokens')

const giftValue = computed(() => {
  if (!gift.value) return '—'
  if (isBalance.value) return formatUsd((gift.value.amount_micros ?? 0) / 1_000_000)
  if (isTokens.value) return formatNumber(gift.value.tokens ?? 0)
  return t('marketing.kindSubscriptionSoon')
})

const giftedModels = computed(() => (gift.value?.models ?? []).map(m => m.name).join(', '))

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
  const days = gift.value?.valid_days ?? 0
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
      <CardTitle class="flex min-w-0 items-center gap-2 text-base">
        <span
          class="inline-flex size-7 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground"
          aria-hidden="true"
        >
          <MorphIcon :icon="Gift" reducedMotion="user" class="size-4" />
        </span>
        <span class="truncate">{{ title }}</span>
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
        <span v-if="isTokens" class="text-xs tracking-wide text-muted-foreground uppercase">Tokens</span>
      </div>

      <div class="flex flex-col gap-1 text-xs text-muted-foreground">
        <div class="flex gap-2">
          <span class="font-medium text-foreground">{{ gift?.title || t('marketing.unnamedGift') }}</span>
          <span>{{ validDays() }}</span>
        </div>
        <div v-if="giftedModels" class="flex gap-2">
          <span class="font-medium text-foreground">{{ t('marketing.colModels') }}</span>
          <span class="truncate">{{ giftedModels }}</span>
        </div>
      </div>

      <div class="text-xs text-muted-foreground">
        {{ t('rewards.taskProgress', { done: String(activity.progress.current), total: String(activity.progress.target ?? 0) }) }}
        <template v-if="activity.daily_limit"> · {{ t('rewards.dailyProgress', { used: String(activity.claimed_today), limit: String(activity.daily_limit) }) }}</template>
        <template v-if="activity.verification_required && !activity.claimed"> · {{ t('rewards.verifyOnClaim') }}</template>
      </div>
      <Progress :model-value="progressPct" class="h-1.5" />

      <section
        v-if="activity.tasks.length"
        class="flex flex-col gap-2"
        data-testid="activity-tasks"
      >
        <h3 class="text-xs font-medium text-foreground">{{ t('rewards.tasksTitle') }}</h3>
        <MarketingConditionSummary :conditions="activity.tasks" prefix="gate" />
      </section>

      <div class="mt-auto flex flex-wrap items-center justify-end gap-2 pt-1">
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
