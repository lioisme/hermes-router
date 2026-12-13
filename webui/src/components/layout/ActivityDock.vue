<script setup lang="ts">
/**
 * Bottom-left activity dock: popup activities only, one fetch per session.
 * Hidden on `/rewards`; dismissing records code → business-day expiry locally.
 */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { rewardsApi, type RewardActivityDto } from '@/api'
import { t } from '@/locales'
import { ActivityCard } from '@/lib/components'
import { useAsyncData } from '@/composables/useAsyncData'
import { STORAGE_KEYS, localGet, localSet } from '@/lib/storage'
import { notifyFromApiError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'

const route = useRoute()
const handle = useAsyncData(signal => rewardsApi.activities(signal))
const activities = computed(() => handle.data.value ?? [])
const state = ref<'idle' | 'opening' | 'revealed'>('idle')
const awarded = ref(0)
let timer: ReturnType<typeof setTimeout> | null = null

/** Local "dismissed" popup activities: `code → expiry epoch seconds` (business day). */
function readDismissed(): Record<string, number> {
  const raw = localGet(STORAGE_KEYS.dismissedActivities)
  if (!raw) return {}
  try {
    const parsed: unknown = JSON.parse(raw)
    if (parsed && typeof parsed === 'object') {
      const out: Record<string, number> = {}
      for (const [code, until] of Object.entries(parsed as Record<string, unknown>)) {
        if (typeof until === 'number' && Number.isFinite(until)) out[code] = until
      }
      return out
    }
    return {}
  }
  catch {
    return {}
  }
}

const epochOf = (iso: string | null | undefined): number => {
  const ms = iso ? Date.parse(iso) : Number.NaN
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : 0
}

const nowSecs = (): number => Math.floor(Date.now() / 1000)
const clock = ref(nowSecs())
const dismissed = ref(readDismissed())

function pruneDismissed(): void {
  const next: Record<string, number> = {}
  for (const [code, until] of Object.entries(dismissed.value)) {
    if (until > clock.value) next[code] = until
  }
  if (Object.keys(next).length !== Object.keys(dismissed.value).length) {
    dismissed.value = next
    localSet(STORAGE_KEYS.dismissedActivities, JSON.stringify(next))
  }
}

const claimable = computed(() =>
  activities.value.filter(a =>
    a.popup && a.claimable && !a.claimed && (dismissed.value[a.code] ?? 0) <= clock.value))
const visible = computed(() => route.path !== '/rewards' && claimable.value.length > 0)
const activity = computed<RewardActivityDto | null>(() => claimable.value[0] ?? null)
const extra = computed(() => claimable.value.length - 1)

function dismiss() {
  const target = activity.value
  if (!target) return
  // next_reset_at = next business-day boundary (UTC+8); fall back to 24h.
  const until = epochOf(target.next_reset_at) || clock.value + 86_400
  dismissed.value = { ...dismissed.value, [target.code]: until }
  pruneDismissed()
  localSet(STORAGE_KEYS.dismissedActivities, JSON.stringify(dismissed.value))
}

async function claim() {
  const target = activity.value
  if (!target || state.value !== 'idle') return
  state.value = 'opening'
  try {
    const out = await rewardsApi.claimActivity(target.id)
    awarded.value = out.gift.kind === 'balance'
      ? (out.balance_micros ?? 0)
      : (out.cards[0]?.tokens_total ?? out.gift.tokens ?? 0)
    state.value = 'revealed'
    notifySuccess('rewards.claimSuccess')
    timer = setTimeout(() => {
      state.value = 'idle'
      void handle.run()
    }, 900)
  } catch (e) {
    state.value = 'idle'
    notifyFromApiError(e)
  }
}

onBeforeUnmount(() => {
  if (timer) clearTimeout(timer)
  if (ticker) clearInterval(ticker)
  document.removeEventListener('visibilitychange', onVisibility)
})

let ticker: ReturnType<typeof setInterval> | null = null
let ticks = 0
function onVisibility(): void {
  if (document.visibilityState !== 'visible') return
  clock.value = nowSecs()
  pruneDismissed()
  void handle.run()
}
onMounted(() => {
  document.addEventListener('visibilitychange', onVisibility)
  ticker = setInterval(() => {
    clock.value = nowSecs()
    pruneDismissed()
    // Re-fetch claimability every 5 minutes (cross-day stays honest).
    if (++ticks % 5 === 0) void handle.run()
  }, 60_000)
})
</script>

<template>
  <Transition name="reward-dock">
    <div
      v-if="visible && activity"
      class="fixed bottom-[calc(1rem+env(safe-area-inset-bottom))] left-[calc(1rem+env(safe-area-inset-left))] z-40 w-[min(20rem,calc(100vw-2rem))]"
      data-testid="activity-dock"
    >
      <div
        v-if="extra > 0"
        aria-hidden="true"
        class="reward-dock__stack absolute inset-x-3 -bottom-1 h-3 bg-primary/25 blur-sm"
      />
      <ActivityCard
        :activity="activity"
        variant="dock"
        :state="state"
        :awarded="awarded"
        @claim="claim"
      />
      <Button
        variant="secondary"
        size="icon-xs"
        class="absolute -right-2 -top-2 z-50 rounded-full shadow-sm"
        :aria-label="t('common.close')"
        data-testid="activity-dock-dismiss"
        @click="dismiss"
      >
        <MorphIcon :icon="X" reducedMotion="user" />
      </Button>
      <span
        v-if="extra > 0"
        class="absolute -left-2 -top-2 rounded-full bg-primary px-1.5 py-0.5 text-2xs font-semibold text-primary-foreground shadow-sm"
        :aria-label="t('rewards.activitiesTitle') + ` +${extra}`"
      >+{{ extra }}</span>
    </div>
  </Transition>
</template>

<style scoped>
.reward-dock-enter-active,
.reward-dock-leave-active { transition: opacity 220ms ease, transform 220ms ease; }
.reward-dock-enter-from,
.reward-dock-leave-to { opacity: 0; transform: translateY(10px) scale(.98); }
.reward-dock__stack {
  border-bottom-left-radius: calc(var(--radius) * 1.6);
  border-bottom-right-radius: calc(var(--radius) * 1.6);
}
@media (prefers-reduced-motion: reduce) {
  .reward-dock-enter-active,
  .reward-dock-leave-active { transition: none; }
}
</style>
