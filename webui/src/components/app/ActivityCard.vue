<script setup lang="ts">
/**
 * Activity reward card: real card texture + claim reveal.
 *
 * One implementation serves the bottom-left dock (compact) and the activity
 * center tile. The parent owns the state machine (idle → opening → revealed);
 * this component only renders and emits claim.
 */
import { computed } from 'vue'
import { Check, Gift, KeyRound } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { Button } from '@/components/ui/button'
import { formatNumber, formatUsd } from '@/lib/money'
import type { RewardActivityDto } from '@/api'

const props = withDefaults(defineProps<{
  activity: RewardActivityDto
  variant?: 'dock' | 'tile'
  state?: 'idle' | 'opening' | 'revealed'
  /** Awarded amount in the gift's own unit (micros for balance, tokens for tokens). */
  awarded?: number
  /** Global single-flight: while another claim runs this card only renders. */
  disabled?: boolean
}>(), {
  variant: 'tile',
  state: 'idle',
  awarded: 0,
  disabled: false,
})

const emit = defineEmits<{
  (e: 'claim'): void
  (e: 'view-tasks'): void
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

const awardedText = computed(() => {
  if (isBalance.value) return formatUsd((props.awarded || (gift.value?.amount_micros ?? 0)) / 1_000_000)
  if (isTokens.value) return formatNumber(props.awarded || (gift.value?.tokens ?? 0))
  return ''
})

const giftedModels = computed(() => (gift.value?.models ?? []).map(m => m.name).join(', '))

const serial = computed(() => props.activity.code.replace(/^activity_/, '').slice(-8).toUpperCase())
const busy = computed(() => props.state !== 'idle')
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

function activate() {
  if (!claimable.value || busy.value || props.disabled) return
  emit('claim')
}
</script>

<template>
  <div class="w-full">
    <Button
      variant="ghost"
      type="button"
      class="reward-card h-auto p-0"
      :class="[`reward-card--${variant}`, `is-${state}`]"
      :disabled="!claimable || busy || disabled"
      :aria-label="`${title}: ${t('rewards.claim')}`"
      data-testid="activity-card"
      @click="activate"
    >
      <span class="reward-card__glow" aria-hidden="true" />
      <span class="reward-card__inner">
        <span class="reward-card__face reward-card__front">
          <span class="reward-card__sheen" aria-hidden="true" />
          <span class="flex items-center gap-2">
            <span class="reward-card__emblem">
              <MorphIcon :icon="Gift" reducedMotion="user" class="size-4" />
            </span>
            <span class="reward-card__eyebrow">{{ t('rewards.activityEyebrow') }}</span>
            <span class="reward-card__serial">{{ serial }}</span>
            <span v-if="activity.popup" class="reward-card__popup">{{ t('rewards.popupBadge') }}</span>
          </span>
          <span
            v-if="!claimable"
            class="reward-card__badge absolute right-3 top-3 z-10 rounded-full bg-background/90 px-3 py-1 text-xs font-medium text-muted-foreground ring-1 ring-border"
          >
            {{ statusText }}
          </span>
          <span class="reward-card__title">{{ title }}</span>
          <span class="reward-card__value">
            <span class="tabular-nums">{{ giftValue }}</span>
            <span v-if="isTokens" class="reward-card__unit">Tokens</span>
          </span>
          <span class="reward-card__rewards">
            <span class="reward-card__reward">
              <span class="reward-card__reward-name">{{ gift?.title || t('marketing.unnamedGift') }}</span>
              <span>{{ validDays() }}</span>
            </span>
            <span v-if="giftedModels" class="reward-card__reward">
              <span class="reward-card__reward-name">{{ t('marketing.colModels') }}</span>
              <span>{{ giftedModels }}</span>
            </span>
          </span>
          <span class="mt-auto flex items-end justify-between gap-3">
            <span class="reward-card__meta">
              {{ t('rewards.taskProgress', { done: String(activity.progress.current), total: String(activity.progress.target ?? 0) }) }}
              <template v-if="activity.daily_limit"> · {{ t('rewards.dailyProgress', { used: String(activity.claimed_today), limit: String(activity.daily_limit) }) }}</template>
              <template v-if="activity.verification_required && !activity.claimed"> · {{ t('rewards.verifyOnClaim') }}</template>
            </span>
            <span class="reward-card__cta">{{ t('rewards.claim') }}</span>
          </span>
        </span>
        <span class="reward-card__face reward-card__back" aria-hidden="true">
          <span class="reward-card__sheen" />
          <span class="reward-card__emblem reward-card__emblem--ok">
            <MorphIcon :icon="Check" reducedMotion="user" class="size-5" />
          </span>
          <span class="reward-card__back-title">{{ t('rewards.claimed') }}</span>
          <span class="reward-card__back-value tabular-nums">{{ isBalance ? '' : '+' }}{{ awardedText }}</span>
          <span v-if="isTokens" class="reward-card__unit">Tokens</span>
        </span>
      </span>
      <span
        class="sr-only"
        aria-live="polite"
      >{{ state === 'revealed' ? t('rewards.claimed') : '' }}</span>
    </Button>
    <Button
      v-if="variant === 'tile' && activity.tasks.length"
      variant="ghost"
      size="sm"
      class="mt-2"
      data-testid="activity-tasks"
      @click="emit('view-tasks')"
    >
      {{ t('rewards.viewTasks', { n: String(activity.tasks.length) }) }}
    </Button>
    <Button
      v-if="variant === 'tile' && needsBindingToken && !activity.claimed"
      variant="ghost"
      size="sm"
      class="mt-2"
      data-testid="activity-reauth"
      @click="emit('reauth')"
    >
      <MorphIcon :icon="KeyRound" reducedMotion="user" data-icon="inline-start" />
      {{ t('rewards.reauthGithub') }}
    </Button>
  </div>
</template>

<style scoped>
.reward-card {
  --card-foil: color-mix(in oklch, var(--primary) 72%, white 28%);
  --card-deep: color-mix(in oklch, var(--primary) 82%, black 18%);
  --reward-card-radius: calc(var(--radius) * 1.6);
  position: relative;
  display: flex;
  width: 100%;
  perspective: 1200px;
  border-radius: var(--reward-card-radius);
  padding: 1px;
  background:
    linear-gradient(135deg, color-mix(in oklch, var(--card-foil) 65%, transparent),
      color-mix(in oklch, var(--card-deep) 55%, transparent) 42%,
      color-mix(in oklch, var(--card-foil) 70%, transparent));
  box-shadow:
    0 1px 0 0 color-mix(in oklch, white 35%, transparent) inset,
    0 18px 40px -24px color-mix(in oklch, var(--card-deep) 70%, transparent);
  text-align: left;
  color: var(--primary-foreground);
  transition: transform 220ms ease, box-shadow 220ms ease;
}
.reward-card:hover:not(:disabled),
.reward-card:focus-visible {
  transform: translateY(-2px);
  box-shadow:
    0 1px 0 0 color-mix(in oklch, white 45%, transparent) inset,
    0 22px 46px -22px color-mix(in oklch, var(--card-deep) 80%, transparent);
}
.reward-card:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 3px;
}
.reward-card:disabled { cursor: default; }
.reward-card--dock { max-width: 20rem; }
.reward-card--tile { min-height: 230px; }

.reward-card__inner {
  position: relative;
  display: flex;
  width: 100%;
  height: 100%;
  border-radius: inherit;
  transform-style: preserve-3d;
  transition: transform 520ms cubic-bezier(.2,.8,.2,1);
}
.reward-card.is-opening .reward-card__inner { transform: rotateY(-180deg); }
.reward-card.is-revealed .reward-card__inner { transform: rotateY(-180deg); }

.reward-card__face {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 10px;
  width: 100%;
  min-height: 168px;
  padding: 14px 16px;
  border-radius: inherit;
  overflow: hidden;
  backface-visibility: hidden;
  background:
    radial-gradient(120% 90% at 12% 8%, color-mix(in oklch, white 26%, transparent), transparent 52%),
    linear-gradient(150deg, var(--card-foil), var(--card-deep) 62%, color-mix(in oklch, var(--card-deep) 80%, black 20%));
}
.reward-card--dock .reward-card__face { min-height: 0; }
.reward-card__back {
  position: absolute;
  inset: 0;
  transform: rotateY(180deg);
  align-items: center;
  justify-content: center;
  text-align: center;
}
.reward-card__sheen {
  position: absolute;
  inset: -40% -20% auto;
  height: 140%;
  background:
    linear-gradient(105deg, transparent 35%, color-mix(in oklch, white 22%, transparent) 48%, transparent 62%);
  transform: translateX(-30%);
  pointer-events: none;
  opacity: .8;
}
.reward-card__badge { border-radius: 999px; }
.reward-card__popup {
  margin-left: auto;
  border-radius: 999px;
  padding: 2px 7px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: .06em;
  background: color-mix(in oklch, white 24%, transparent);
  box-shadow: 0 0 0 1px color-mix(in oklch, white 28%, transparent) inset;
}
.reward-card:hover:not(:disabled) .reward-card__sheen { transform: translateX(18%); transition: transform 900ms ease; }
.reward-card__glow {
  position: absolute;
  inset: -18%;
  border-radius: inherit;
  background: radial-gradient(closest-side, color-mix(in oklch, var(--card-foil) 32%, transparent), transparent 72%);
  filter: blur(18px);
  opacity: 0;
  transition: opacity 240ms ease;
  pointer-events: none;
}
.reward-card.is-opening .reward-card__glow,
.reward-card.is-revealed .reward-card__glow { opacity: 1; }
.reward-card__emblem {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 9px;
  background: color-mix(in oklch, white 18%, transparent);
  box-shadow: 0 0 0 1px color-mix(in oklch, white 24%, transparent) inset;
}
.reward-card__emblem--ok { width: 44px; height: 44px; border-radius: 999px; background: color-mix(in oklch, white 26%, transparent); }
.reward-card__eyebrow { font-size: 11px; letter-spacing: .14em; text-transform: uppercase; opacity: .82; }
.reward-card__serial { font-family: var(--font-mono, ui-monospace, monospace); font-size: 10px; letter-spacing: .08em; opacity: .62; }
.reward-card__title { font-size: 15px; font-weight: 600; line-height: 1.25; }
.reward-card__value { display: flex; align-items: baseline; gap: 6px; font-size: 30px; font-weight: 700; letter-spacing: -.02em; line-height: 1; }
.reward-card--dock .reward-card__value { font-size: 22px; }
.reward-card__unit { font-size: 10px; font-weight: 500; letter-spacing: .12em; text-transform: uppercase; opacity: .7; }
.reward-card__rewards { display: flex; flex-direction: column; gap: 2px; font-size: 11px; line-height: 1.35; opacity: .92; }
.reward-card__reward { display: flex; min-width: 0; align-items: baseline; gap: 6px; }
.reward-card__reward-name { max-width: 46%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.reward-card__meta { font-size: 11px; opacity: .78; }
.reward-card__cta {
  border-radius: 999px;
  padding: 5px 12px;
  font-size: 12px;
  font-weight: 600;
  color: var(--primary);
  background: var(--primary-foreground);
  box-shadow: 0 6px 18px -10px color-mix(in oklch, black 50%, transparent);
  white-space: nowrap;
}
.reward-card__back-title { font-size: 12px; letter-spacing: .12em; text-transform: uppercase; opacity: .8; }
.reward-card__back-value { font-size: 34px; font-weight: 800; line-height: 1; }

@media (prefers-reduced-motion: reduce) {
  .reward-card, .reward-card__inner, .reward-card__sheen, .reward-card__glow { transition: none !important; }
  .reward-card.is-opening .reward-card__inner,
  .reward-card.is-revealed .reward-card__inner { transform: none; }
  .reward-card__inner { transform-style: flat; }
  .reward-card__back { display: none; }
  .reward-card.is-revealed .reward-card__front { opacity: 0; }
  .reward-card__front { transition: opacity 180ms ease; }
}
</style>
