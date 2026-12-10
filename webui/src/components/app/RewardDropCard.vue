<script setup lang="ts">
/**
 * 奖励投放权益卡(WO-166 令①):真实卡面质感 + 点击开卡揭示。
 *
 * 唯一实现:左下角 dock(compact)与奖励中心投放区(tile)同件;
 * 状态机由父层驱动(idle → opening → revealed),本件只呈现 + 发 claim 事件。
 * v25:遍历展示全部奖励;未达成门槛时徽标只出「未达成/不可领取」。
 * 动效只在 `prefers-reduced-motion: no-preference` 下启用(3D 翻卡);
 * 减弱动效 = 淡入淡出 + 结果文字,零信息损失。
 */
import { computed } from 'vue'
import { Check, Gift } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { Button } from '@/components/ui/button'
import { formatNumber } from '@/lib/money'
import type { RewardDropDto } from '@/api'

const props = withDefaults(defineProps<{
  drop: RewardDropDto
  variant?: 'dock' | 'tile'
  state?: 'idle' | 'opening' | 'revealed'
  awarded?: number
  /** 全局领取单飞:另一张卡领取中时,本卡只呈现不可点。 */
  disabled?: boolean
}>(), {
  variant: 'tile',
  state: 'idle',
  awarded: 0,
  disabled: false,
})

const emit = defineEmits<{ (e: 'claim'): void }>()

const title = computed(() => {
  const names = props.drop.rewards.map(r => r.title || t('marketing.unnamedReward'))
  return props.drop.title || names.join(' + ') || props.drop.code
})
const totalTokens = computed(() => props.drop.rewards.reduce((n, r) => n + r.tokens, 0))
const grantedTokens = computed(() => (props.awarded > 0 ? props.awarded : totalTokens.value))
const serial = computed(() => props.drop.code.replace(/^dp_/, '').slice(-8).toUpperCase())
const busy = computed(() => props.state !== 'idle')
const claimable = computed(() => props.drop.claimable && !props.drop.claimed)
const unmetGates = computed(() => props.drop.gates.filter(g => !g.passed))

/** 徽标只表达真实状态:未达成门槛绝不显示「可领取」。 */
const statusText = computed(() => {
  if (props.drop.claimed) return t('rewards.claimed')
  if (props.drop.claimable) return t('rewards.claimable')
  if (unmetGates.value.length) return t('rewards.gateUnmet')
  return t('rewards.unavailable')
})

function rewardValid(r: { valid_days: number }): string {
  return r.valid_days > 0
    ? t('rewards.rewardDays', { days: String(r.valid_days) })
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
      data-testid="reward-drop-card"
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
            <span class="reward-card__eyebrow">{{ t('rewards.drops.title') }}</span>
            <span class="reward-card__serial">{{ serial }}</span>
          </span>
          <span
            v-if="!claimable"
            class="reward-card__badge absolute right-3 top-3 z-10 rounded-full bg-background/90 px-3 py-1 text-xs font-medium text-muted-foreground ring-1 ring-border"
          >
            {{ statusText }}
          </span>
          <span class="reward-card__title">{{ title }}</span>
          <span class="reward-card__value">
            <span class="tabular-nums">{{ formatNumber(totalTokens) }}</span>
            <span class="reward-card__unit">Tokens</span>
          </span>
          <span class="reward-card__rewards">
            <span
              v-for="r in drop.rewards"
              :key="r.id"
              class="reward-card__reward"
            >
              <span class="reward-card__reward-name">{{ r.title || t('marketing.unnamedReward') }}</span>
              <span class="tabular-nums">{{ formatNumber(r.tokens) }}</span>
              <span>{{ rewardValid(r) }}</span>
              <span v-if="r.stock_remaining !== null">{{ t('rewards.stockRemaining', { n: String(r.stock_remaining) }) }}</span>
            </span>
          </span>
          <span class="mt-auto flex items-end justify-between gap-3">
            <span class="reward-card__meta">
              <template v-if="drop.gates.length"> {{ t('rewards.gates') }} {{ drop.gates.length }}</template>
              <template v-if="drop.verification_required && !drop.claimed"> · {{ t('rewards.verifyOnClaim') }}</template>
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
          <span class="reward-card__back-value tabular-nums">+{{ formatNumber(grantedTokens) }}</span>
          <span class="reward-card__unit">Tokens</span>
        </span>
      </span>
      <span
        class="sr-only"
        aria-live="polite"
      >{{ state === 'revealed' ? t('rewards.claimed') : '' }}</span>
    </Button>
    <!-- 未达成门槛 = 卡外折叠区(不把 button 嵌进 button)。 -->
    <details
      v-if="unmetGates.length"
      class="reward-card__unmet mt-2 rounded-md border bg-muted px-3 py-2 text-xs"
      data-testid="reward-drop-unmet"
    >
      <summary class="cursor-pointer text-muted-foreground">
        {{ t('rewards.unmetGatesCount', { n: unmetGates.length }) }}
      </summary>
      <ul class="mt-1 flex flex-col gap-1">
        <li
          v-for="gate in unmetGates"
          :key="gate.id"
          class="flex flex-col"
        >
          <span class="font-medium">{{ gate.title || gate.code }}</span>
          <span v-if="gate.description" class="text-muted-foreground">{{ gate.description }}</span>
          <span class="text-muted-foreground tabular-nums">
            {{ gate.progress.known ? `${gate.progress.current}/${gate.progress.target ?? 0}` : t('rewards.progressUnknown') }}
          </span>
        </li>
      </ul>
    </details>
  </div>
</template>

<style scoped>
.reward-card {
  --card-foil: color-mix(in oklch, var(--primary) 72%, white 28%);
  --card-deep: color-mix(in oklch, var(--primary) 82%, black 18%);
  /* 半径单一来源:卡面 / 遮罩 / 内层裁切全部取这一枚派生变量。 */
  --reward-card-radius: calc(var(--radius) * 1.6);
  position: relative;
  display: flex;
  width: 100%;
  /* 3D 翻转需要透视锚点;放在卡本体,inner 只做旋转。 */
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
.reward-card--tile { min-height: 220px; }

.reward-card__inner {
  position: relative;
  display: flex;
  width: 100%;
  height: 100%;
  border-radius: inherit;
  /* overflow 非 visible 会把 preserve-3d 强制降为 flat(翻转失真的根因);
     裁切交给两个 face 各自承担。 */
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
.reward-card__unmet summary { list-style-position: inside; }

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
