<script setup lang="ts">
/**
 * **Uptime Bars**（BROMINE_V1 D4 → IODINE_V1 D2 → **URANIUM_V1 D9 令⑩引擎化**）。
 *
 * 令①(IODINE)逐字：「『未知』与『正常/波动/不可用』同高，条下不显示文本；时间区间
 * 可在设置中管理。」
 * 令⑩(URANIUM 第九十一次)逐字：「Uptime Bars 要求是使用标准的、规范的、成熟的开源
 * 组件库，禁止手写手搓」——视觉体改由本仓在册图表引擎 `@unovis/vue`（STACK_V1 R-40
 * 准入）渲染；交互壳（共享浮层 / 键盘逐桶 / sr-only 等值表 / 骨架 / 缺桶灰条 /
 * 错误条;UNTRITRIUM 批2 令⑦:错误态非交互,零重试）保持原契约。命中层 = 同轨透明**数据图元命中面**（`aria-hidden`、
 * 零焦点、零动作），不是官方 `Button` 组合；键盘走外层 `role=img` 的 ←/→。
 *
 * ## 判据（既有不变量续用）
 *  * 四态 + 缺桶**同高**（sm 16px / md 20px）；`unknown` 只换色不换高；
 *  * 条轨容器内**零文本节点**；汇总只入 `aria-label` 与浮层；
 *  * 浮层锚点 = 当前桶的**真实 DOM 元素**（交互壳按钮），不是整组容器；
 *  * 窗口只读服务端 `window_days`，本件零本地 30 回落；
 *  * 外层 `role="img"` + `aria-label`；`sr-only` 逐日列表保留；整组单枚 `AppTooltip`，
 *    键盘 ←/→ 逐桶移动浮层（禁 30 枚独立浮层）。
 *
 * ## 引擎契约（D9）
 *  * 视觉 = `VisXYContainer + VisGroupedBars`（每桶 y=1、按状态着色、3px 宽、1px 圆角）；
 *  * 命中 = 同轨透明 `Button` 排（`data-testid="uptime-bar"` / `data-state` 既有锚位，
 *    零文本 = 令①；`tabindex="-1"`，键盘走外层 role=img 的 ←/→）。
 */
import { computed, onBeforeUnmount, ref } from 'vue'
import { t } from '@/locales'
import { TOOLTIP_HOVER_CLOSE_MS } from '@/lib/float'
import { formatPercent, formatAxisDay, formatAxisHour, EMPTY_VALUE } from '@/lib/format'
import { formatQty } from '@/lib/number'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { Skeleton } from '@/components/ui/skeleton'
import { useRevealGate } from '@/composables/useRevealGate'
import { evenBuckets } from '@/lib/chartBuckets'
import { VisGroupedBar, VisXYContainer } from '@unovis/vue'
import type { UptimeBucketDto, UptimeSummaryDto } from '@/api'

const props = withDefaults(defineProps<{
  buckets?: readonly UptimeBucketDto[]
  summary?: UptimeSummaryDto | null
  /** 窗口词（调用方按 grain 翻译，如「近 3 小时」/「近 30 天」；134次令⑨ 随窗同源） */
  windowText?: string
  /** `sm` = 表格内；`md` = 详情 */
  size?: 'sm' | 'md'
  loading?: boolean
  /** 错误态：显式失败，不伪造绿条 */
  error?: boolean
  /** UNTRIENNIUM_V1 令⑪：恒 N 槽呈现（0 = 旧形态，条数 = 真实桶数）。
   *  UNQUADUNIUM_V1 令⑤:给出窗口起止时按**窗口均分** N 槽（每针 = 窗口/N），
   *  源桶按重叠时长摊入；缺段 = unknown 灰针。 */
  slots?: number
  /** 窗口真实起止(epoch 秒;缺省 = 老服务端,退回顺序映射) */
  windowStart?: number | null
  windowEnd?: number | null
}>(), {
  buckets: () => [],
  summary: null,
  days: 0,
  size: 'sm',
  loading: false,
  error: false,
  slots: 0,
  windowStart: null,
  windowEnd: null,
})

/** 状态 → 引擎色（语义令牌；与 --color-success/warning/destructive 同源） */
const BAR_COLOR = {
  healthy: 'var(--success)',
  flapping: 'var(--warning)',
  down: 'var(--destructive)',
  unknown: 'color-mix(in oklab, var(--muted-foreground) 40%, transparent)',
} as const

const STATE_KEY = {
  healthy: 'models.statusHealthy',
  flapping: 'models.statusFlapping',
  down: 'models.statusDown',
  unknown: 'models.statusUnknown',
} as const

const bars = computed(() => props.buckets)
// UNTRIHEXIUM_V1 令⑨:桶数 = 服务端窗口真值(≤48h 小时桶 / >48h 日桶);
// 旧 shownDays(days 回落)退役 —— 占位/骨架全以**真实桶数**为界,零本地窗口。
// UNTRIENNIUM_V1 令⑪:slots>0 时呈现恒 N 槽(模型目录传 24)。
const displayBars = computed<EngineBar[]>(() => {
  const src = bars.value.map(b => ({ date: b.date, state: b.state, calls: b.calls, success_rate: b.success_rate, start: b.start_epoch ?? 0, end: b.end_epoch ?? 0 }))
  const n = props.slots ?? 0
  // UNQUADUNIUM_V1 令⑤:窗口均分 —— 每针 = (windowEnd-windowStart)/N,
  // 源桶按重叠时长摊入;窗口 3 天时 24 根针全部有数,不是最后 3 根。
  if (n > 0 && props.windowStart != null && props.windowEnd != null
    && src.some(b => b.end > b.start)) {
    return evenBuckets(src, props.windowStart, props.windowEnd, n)
      .map(b => ({
        date: b.date,
        state: b.state as EngineBar['state'],
        calls: b.calls,
        success_rate: b.success_rate,
        start: b.start,
        end: b.end,
      }))
  }
  if (n <= 0) return src
  if (src.length > n) {
    // 聚合:每组 ceil(len/n) 桶,状态取最坏态(healthy<flapping<down 保守序),
    // 样本求和、成功率均值;日期 = 组末桶(悬停对齐真实时段)。
    const group = Math.ceil(src.length / n)
    const out: EngineBar[] = []
    for (let i = 0; i < src.length; i += group) {
      const slice = src.slice(i, i + group)
      const state: EngineBar['state'] = slice.some(b => b.state === 'down')
        ? 'down'
        : slice.some(b => b.state === 'flapping')
          ? 'flapping'
          : slice.every(b => b.state === 'healthy')
            ? 'healthy'
            : 'unknown'
      const rates = slice.map(b => b.success_rate).filter((r): r is number => r !== null)
      const last = slice[slice.length - 1]
      out.push({
        date: last ? last.date : null,
        state,
        calls: slice.reduce((s, b) => s + b.calls, 0),
        success_rate: rates.length ? rates.reduce((a, b) => a + b, 0) / rates.length : null,
        start: last?.start ?? 0,
        end: last?.end ?? 0,
      })
    }
    return out
  }
  // 缺段左补 unknown(灰针同高,诚实呈现不铺绿 —— IODINE 令①/BERKELIUM 缺桶律)
  const pad: EngineBar[] = Array.from(
    { length: n - src.length },
    () => ({ date: null, state: 'unknown' as const, calls: 0, success_rate: null, start: 0, end: 0 }),
  )
  return [...pad, ...src]
})
const shownBuckets = computed(() => Math.max(1, displayBars.value.length))
const skeletonCount = computed(() => Math.min(props.slots > 0 ? props.slots : shownBuckets.value, 30))
const pct = computed(() => formatPercent(props.summary?.uptime_ratio ?? 0))
const hasObserved = computed(() => (props.summary?.observed ?? 0) > 0)
const ariaLabel = computed(() => t('models.uptimeAria', {
  window: props.windowText ?? t('models.uptimeWindowUnknown'),
  pct: hasObserved.value ? pct.value : t('models.uptimeNoData'),
}))

/** 引擎数据 = 展示桶(真实桶 + 缺桶占位/聚合;同高、灰、无锚)—— 缺桶诚实呈现不铺绿 */
// UNTRITRIUM 批4:桶率分母 0 ⇒ null(浮层渲染空值占位符,不伪装 0%)
// start/end = 桶(或均分针)覆盖的 epoch 秒区间,供 tooltip 本地时间呈现(WO-141 令④)
interface EngineBar { date: string | null, state: keyof typeof BAR_COLOR, calls: number, success_rate: number | null, start: number, end: number }

/**
 * WO-141 令④(单位/时间统一):tooltip 时间一律**用户本地时区**呈现(与全站
 * formatDateTime 同轨),弃 UTC 日串原样直出。粒度按桶跨度判:≥1 天 = 日桶
 * 显 `M/D`;小时桶显 `M/D HH:mm`(与图表轴标签同款格式化器,呈现一致)。
 */
function bucketTime(b: EngineBar): string {
  if (!b.start && !b.end) return b.date ?? EMPTY_VALUE
  const d = new Date(b.start * 1000)
  return b.end - b.start >= 86_400 ? formatAxisDay(d) : formatAxisHour(d)
}

const barHeight = computed(() => (props.size === 'md' ? 20 : 16))
const BAR_STEP = 5 // 3px 条 + 2px 隙（sm 档；md 档条宽同为 3，几何常量单源）
const chartWidth = computed(() => Math.max(1, displayBars.value.length) * BAR_STEP - 2)
const xDomain = computed(() => [-0.5, Math.max(1, displayBars.value.length) - 0.5] as [number, number])

/**
 * **BERKELIUM_V1 D7(第九十四次业主令⑥)改判:视口懒挂整体退役。**
 * AMERICIUM D11 的 `defer`(进入视口前只渲染占位)与 CURIUM D2 的单向懒挂
 * 在长列表上呈现为「滚到哪、哪的状态条才出现」——业主判为割裂并令整改。
 * 目录已客户端分页(每页 ≤24 行),首屏 unovis 实例数有界,D11 的 1C1G 首屏
 * 顾虑已被分页消化 ⇒ 引擎随行同帧渲染,滚动零延迟、零占位闪变。
 */

/** 当前浮层桶（索引 + 真实元素）；null = 关闭 */
const active = ref<{ index: number, el: HTMLElement } | null>(null)
const barEls = ref<Array<HTMLElement | null>>([])

function setBarRef(el: unknown, i: number): void {
  barEls.value[i] = el instanceof HTMLElement ? el : null
}

function activate(index: number, event: PointerEvent | FocusEvent): void {
  const el = event.currentTarget
  if (!(el instanceof HTMLElement)) return
  cancelClear()
  active.value = { index, el }
}

/** 离区宽限:跨 2px 隙不闪;窗内进入下一桶即取消关闭(AMERICIUM D7 令⑦) */
let closeTimer: ReturnType<typeof setTimeout> | null = null
function cancelClear(): void {
  if (closeTimer !== null) {
    clearTimeout(closeTimer)
    closeTimer = null
  }
}

function scheduleClear(): void {
  cancelClear()
  closeTimer = setTimeout(() => {
    closeTimer = null
    active.value = null
  }, TOOLTIP_HOVER_CLOSE_MS)
}

function clear(): void {
  cancelClear()
  active.value = null
}

onBeforeUnmount(cancelClear)

/** 键盘逐桶：←/→ 在展示桶间移动；无激活时从最后一个有观测桶开始。 */
function move(delta: number): void {
  const n = displayBars.value.length
  if (n === 0) return
  let next = active.value?.index ?? Math.max(0, n - 1)
  next = Math.min(n - 1, Math.max(0, next + delta))
  const el = barEls.value[next]
  if (el) active.value = { index: next, el }
}

const activeBucket = computed(() => (active.value ? displayBars.value[active.value.index] ?? null : null))

const barGap = 'gap-0.5'

// MENDELEVIUM_V1 D4(令⑦):一体呈现门 —— 引擎图元落位前条轨保持骨架
// (可见体 = 占位条,非空轨);命中层随引擎同帧出现(禁「透明可点、视觉未画」)。
const engineHost = ref<HTMLElement | null>(null)
const gate = useRevealGate({ host: engineHost })
</script>

<template>
  <AppTooltip
    v-if="!props.error"
    :open="active !== null"
    :anchor-el="active?.el ?? null"
    :interactive="false"
    side="top"
    content-class="min-w-40 p-2 text-xs"
  >
    <!-- eslint-disable-next-line vuejs-accessibility/no-static-element-interactions -- role=img 是图表语义;tabindex + 左右键已实现键盘遍历 -->
    <span
      class="relative inline-flex max-w-full flex-col outline-none focus-visible:ring-1 focus-visible:ring-ring"
      ref="engineHost"
      data-testid="uptime-bars"
      :data-buckets="shownBuckets"
      :data-content-ready="gate.ready.value ? 'true' : 'false'"
      role="img"
      tabindex="0"
      :aria-label="ariaLabel"
      @pointerenter="cancelClear"
      @pointerleave="scheduleClear"
      @blur="clear"
      @keydown.left.prevent="move(-1)"
      @keydown.right.prevent="move(1)"
      @keydown.esc="clear"
    >
      <!-- 骨架（首载/刷新）—— 官方 Skeleton 组合,无视觉图元 -->
      <span
        v-if="props.loading"
        class="flex items-end"
        :class="barGap"
        aria-hidden="true"
      >
        <Skeleton
          v-for="i in skeletonCount"
          :key="i"
          class="uptime-bar-w h-4 rounded-none"
        />
      </span>
      <!-- 视觉体 = @unovis 引擎（成熟开源图表库;条下零文本）
           MENDELEVIUM_V1 D4(令⑦):门未开 ⇒ 引擎不可见但**保持挂载**(揭示判据
           需要 render pass),可见体 = 同高骨架条;命中层与引擎同帧出现。 -->
      <template v-else>
      <span
        :class="gate.ready.value ? 'contents' : 'invisible'"
        :aria-hidden="gate.ready.value ? undefined : 'true'"
      >
      <VisXYContainer
        :width="chartWidth"
        :height="barHeight"
        :margin="{ top: 0, right: 0, bottom: 0, left: 0 }"
        :x-domain="xDomain"
        :y-domain="[0, 1]"
        aria-hidden="true"
        class="pointer-events-none"
        :on-render-complete="gate.onRenderComplete"
      >
        <VisGroupedBar
          :data="displayBars"
          :x="(_: EngineBar, i: number) => i"
          :y="[() => 1]"
          :color="(b: EngineBar) => BAR_COLOR[b.state]"
          :group-width="3"
          :rounded-corners="1"
        />
      </VisXYContainer>
      <!-- 命中层 = 透明 span 排（零视觉、零动作件 —— LUMEN D7「浮层触发器内禁动作件」
           续用;指针只负责开浮层,键盘走外层 role=img 的 ←/→;既有 testid/data-state 锚位） -->
      <span
        v-if="!props.loading"
        class="absolute inset-0 flex h-full items-stretch"
        :class="barGap"
        aria-hidden="true"
      >
        <span
          v-for="(bucket, i) in displayBars"
          :key="`${bucket.date ?? 'pad'}-${i}`"
          :ref="(el: unknown) => setBarRef(el, i)"
          class="uptime-bar-w h-full shrink-0"
          :data-state="bucket.state"
          data-testid="uptime-bar"
          @pointerenter="activate(i, $event)"
        />
      </span>
      </span>
      <!-- 门未开:同高骨架条(绝对定位盖住不可见引擎,零布局位移) -->
      <span
        v-if="!gate.ready.value && !gate.failed.value"
        class="absolute inset-0 flex items-end"
        :class="barGap"
        aria-hidden="true"
        data-testid="uptime-reveal-gate"
      >
        <Skeleton
          v-for="i in skeletonCount"
          :key="`gate-${i}`"
          class="uptime-bar-w rounded-none"
          :class="size === 'sm' ? 'h-4' : 'h-5'"
        />
      </span>
      <!-- 门失败:显式错误条(禁永久骨架;UNTRITRIUM 批2 令⑦:非交互错误文案,恢复=重进页面) -->
      <span
        v-else-if="gate.failed.value"
        class="absolute inset-x-0 top-0 flex items-center gap-1 text-2xs text-muted-foreground"
        data-testid="uptime-render-error"
      >
        {{ t('common.loadingError') }}
      </span>
      </template>
      <span class="sr-only">
        <span
          v-for="(bucket, i) in displayBars"
          :key="`sr-${bucket.date ?? 'pad'}-${i}`"
        >{{ t('models.uptimeBucket', {
          date: bucket.date ?? EMPTY_VALUE,
          state: t(STATE_KEY[bucket.state]),
          rate: formatPercent(bucket.success_rate),
          calls: formatQty(bucket.calls),
        }) }} </span>
      </span>
    </span>

    <template #content>
      <div
        v-if="activeBucket"
        class="flex flex-col gap-1"
      >
        <p class="font-medium">
          {{ t(STATE_KEY[activeBucket.state]) }}
        </p>
        <p class="text-muted-foreground tabular-nums">
          {{ bucketTime(activeBucket) }}
        </p>
        <p class="text-muted-foreground tabular-nums">
          {{ t('models.statusSamples') }}: {{ formatQty(activeBucket.calls) }}
        </p>
        <p class="text-muted-foreground tabular-nums">
          {{ t('models.columnSuccessRate') }}: {{ formatPercent(activeBucket.success_rate) }}
        </p>
      </div>
    </template>
  </AppTooltip>
  <!-- UNTRITRIUM 批2 令⑦:错误态 = 非交互诚实文案(原重试链接钮退役,恢复 = 重进页面) -->
  <span
    v-else
    class="block h-auto p-0 text-xs text-destructive"
    data-testid="uptime-error"
  >
    {{ t('models.uptimeError') }}
  </span>
</template>

<style scoped>
/* URANIUM_V1 D9:命中层/骨架条宽 = 3px 几何常量单源(禁任意值类;OP-16) */
.uptime-bar-w { width: 3px; }
</style>
