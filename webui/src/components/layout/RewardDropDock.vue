<script setup lang="ts">
/**
 * 左下角投放权益卡(WO-166 令①):质感卡面 + 点击开卡揭示。
 * 每会话一次取数;`/rewards` 页面隐藏(奖励中心已有投放区);整卡点击即领取。
 */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { rewardsApi, type RewardDropDto } from '@/api'
import { t } from '@/locales'
import { RewardDropCard } from '@/lib/components'
import { useAsyncData } from '@/composables/useAsyncData'
import { STORAGE_KEYS, localGet, localSet } from '@/lib/storage'
import { notifyFromApiError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'

const route = useRoute()
const handle = useAsyncData(signal => rewardsApi.drops(signal))
const drops = computed(() => handle.data.value ?? [])
const state = ref<'idle' | 'opening' | 'revealed'>('idle')
const awarded = ref(0)
let timer: ReturnType<typeof setTimeout> | null = null

/** 本机持久化的「已关闭」投放:`code → 过期 epoch 秒`(仅当天,业主令①)。 */
function readDismissed(): Record<string, number> {
  const raw = localGet(STORAGE_KEYS.dismissedDrops)
  if (!raw) return {}
  try {
    const parsed: unknown = JSON.parse(raw)
    // 兼容旧形态 string[](旧实现永久隐藏,升级即视为全部过期)。
    if (Array.isArray(parsed)) return {}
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
    localSet(STORAGE_KEYS.dismissedDrops, JSON.stringify(next))
  }
}

const claimable = computed(() =>
  drops.value.filter(d => d.claimable && (dismissed.value[d.code] ?? 0) <= clock.value))
const visible = computed(() => route.path !== '/rewards' && claimable.value.length > 0)
const drop = computed<RewardDropDto | null>(() => claimable.value[0] ?? null)
const extra = computed(() => claimable.value.length - 1)

function dismiss() {
  const target = drop.value
  if (!target) return
  // 服务端 next_reset_at = 下一业务日界(UTC+8);缺失时保守按 24h。
  const until = epochOf(target.next_reset_at) || clock.value + 86_400
  dismissed.value = { ...dismissed.value, [target.code]: until }
  pruneDismissed()
  localSet(STORAGE_KEYS.dismissedDrops, JSON.stringify(dismissed.value))
}

async function claim() {
  const target = drop.value
  if (!target || state.value !== 'idle') return
  state.value = 'opening'
  try {
    const out = await rewardsApi.claimDrop(target.id)
    awarded.value = out.cards.reduce((sum, c) => sum + c.tokens_total, 0)
    state.value = 'revealed'
    notifySuccess('rewards.drops.claimSuccess', { cards: String(out.cards.length) })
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
    // 跨业务日/长时间停留:5 分钟重取一次服务端可领态(避免“已领取”僵持)。
    if (++ticks % 5 === 0) void handle.run()
  }, 60_000)
})
</script>

<template>
  <Transition name="reward-dock">
    <div
      v-if="visible && drop"
      class="fixed bottom-[calc(1rem+env(safe-area-inset-bottom))] left-[calc(1rem+env(safe-area-inset-left))] z-40 w-[min(20rem,calc(100vw-2rem))]"
      data-testid="reward-drop-dock"
    >
      <div
        v-if="extra > 0"
        aria-hidden="true"
        class="reward-dock__stack absolute inset-x-3 -bottom-1 h-3 bg-primary/25 blur-sm"
      />
      <RewardDropCard
        :drop="drop"
        variant="dock"
        :state="state"
        :awarded="awarded"
        @claim="claim"
      />
      <!-- 关闭钮 = 主 Button 的兄弟(absolute 定位),不嵌套在整卡 Button 内。 -->
      <Button
        variant="secondary"
        size="icon-xs"
        class="absolute -right-2 -top-2 z-50 rounded-full shadow-sm"
        :aria-label="t('common.close')"
        data-testid="reward-drop-dismiss"
        @click="dismiss"
      >
        <MorphIcon :icon="X" reducedMotion="user" />
      </Button>
      <span
        v-if="extra > 0"
        class="absolute -left-2 -top-2 rounded-full bg-primary px-1.5 py-0.5 text-2xs font-semibold text-primary-foreground shadow-sm"
        :aria-label="t('rewards.drops.title') + ` +${extra}`"
      >+{{ extra }}</span>
    </div>
  </Transition>
</template>

<style scoped>
.reward-dock-enter-active,
.reward-dock-leave-active { transition: opacity 220ms ease, transform 220ms ease; }
.reward-dock-enter-from,
.reward-dock-leave-to { opacity: 0; transform: translateY(10px) scale(.98); }
/* 底部叠层阴影与卡面共用同一派生半径(calc(var(--radius) * 1.6))。 */
.reward-dock__stack {
  border-bottom-left-radius: calc(var(--radius) * 1.6);
  border-bottom-right-radius: calc(var(--radius) * 1.6);
}
@media (prefers-reduced-motion: reduce) {
  .reward-dock-enter-active,
  .reward-dock-leave-active { transition: none; }
}
</style>
