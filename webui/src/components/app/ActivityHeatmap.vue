<script setup lang="ts">
/**
 * 活跃度热力图(POLISH_V1 D4 引入;**UNQUADBIUM_V1 令⑩ 根修:回归纯 CSS 网格**)。
 * - GitHub 贡献图形态:列 = 周(近 52 周),行 = 星期(周一→周日);
 * - 每格 = 精确一天,5 档强度(`activityLevel`,账号自身 52 周分位分级 V-8);
 * - **性能根因结案(业主六次投诉)**:URANIUM_V1 D9 把视觉体换成图表引擎
 *   (SVG 364 图元)+ JS 钉几何,侧栏折叠/缩放 = 全量引擎重建 ⇒ 逐次卡顿。
 *   本版回到基线(ba82b8dc)的**纯 CSS 轨道**形态:`minmax(10px, 1fr)` 地板拉伸
 *   轨道 + `aspect-square` 格 —— 折叠/展开/缩放 = 浏览器原生回流,组件内
 *   **零 JS 几何、零 ResizeObserver、零引擎重渲**;拉伸语义 = LANTHANUM D1
 *   业主拍板基线,窄屏达 10px 地板后由容器单向滑动;
 * - 无障碍与浮层:有数据格 = `role="img"` + 预计算 aria(挂载期一次成串,
 *   悬停零重建);单枚共享 AppTooltip(KvRow 三行),锚点 = 当前格真实 DOM;
 * - 月份刻度在每月首个出现的周列上方;日键为用户本地时区日(W4)。
 */
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { t } from '@/locales'
import { TOOLTIP_HOVER_CLOSE_MS } from '@/lib/float'
import { formatQty } from '@/lib/number'
import AppTooltip from '@/components/app/AppTooltip.vue'
import KvRow from '@/components/app/KvRow.vue'
import {
  ACTIVITY_WEEKS,
  HEATMAP_CELL_GAP_PX,
  HEATMAP_CELL_MIN_PX,
  HEATMAP_LABEL_COL_PX,
  HEATMAP_MONTH_GAP_PX,
  HEATMAP_MONTH_LABEL_PX,
  aggregateByDay,
  type ActivityCell,
  type DailyRowLike,
} from '@/lib/domain/activity'

const props = defineProps<{
  /** /v1/usage/daily 行(需覆盖近 52 周窗口,本地时区日键) */
  days: DailyRowLike[]
}>()

const matrix = computed(() => aggregateByDay(props.days))

const CELL_RADIUS_PX = 2
const MONTH_TICK_SPANS = 4

/** 5 档强度 → 色(0 档弱底;与图例同卡) */
const LEVEL_COLOR: Record<ActivityCell['level'], string> = {
  0: 'var(--muted)',
  1: 'color-mix(in oklab, var(--brand) 20%, transparent)',
  2: 'color-mix(in oklab, var(--brand) 40%, transparent)',
  3: 'color-mix(in oklab, var(--brand) 65%, transparent)',
  4: 'color-mix(in oklab, var(--brand) 90%, transparent)',
}
const LEGEND_LEVELS = [0, 1, 2, 3, 4] as const

const WEEKDAY_TICKS: Array<{ row: number, key: 'weekday1' | 'weekday3' | 'weekday5' }> = [
  { row: 0, key: 'weekday1' },
  { row: 2, key: 'weekday3' },
  { row: 4, key: 'weekday5' },
]

function monthLabel(ym: string): string {
  const [, m] = ym.split('-')
  return String(Number(m))
}

/**
 * OSMIUM_V1 D14(V71):提示 = 三行「名 + 值」(KvRow),名与值取既有单源;
 * 无障碍名与浮层吃同一份三元组 ⇒ 零第二套口径。
 */
function cellRows(date: string, calls: number, tokens: number) {
  return [
    { label: t('metrics.time'), value: date },
    { label: t('metrics.requests'), value: formatQty(calls) },
    { label: t('metrics.tokens'), value: formatQty(tokens) },
  ]
}

/**
 * 平面格预计算(一次遍历):aria 串、浮层行、内联定位/配色全部在数据变更时
 * **一次成串** —— 悬停/折叠不触发任何逐格字符串重建(令⑩ 性能契约)。
 * 定位 = 显式 gridColumn/gridRow(列主序 = GitHub 贡献图形态;列 1 = 星期刻度,
 * 行 1 = 月份刻度,格从列 2 行 2 起)。
 */
const cells = computed(() => {
  const out: Array<{
    key: string
    aria: string | null
    rows: Array<{ label: string, value: string }>
    style: Record<string, string>
  }> = []
  matrix.value.weeks.forEach((col, c) => {
    col.forEach((cell: ActivityCell, r: number) => {
      const place = { gridColumn: String(c + 2), gridRow: String(r + 2) }
      if (cell.date !== null && cell.calls !== null) {
        const rows = cellRows(cell.date, cell.calls, cell.tokens)
        out.push({
          key: `cell-${c}-${r}`,
          aria: rows.map(x => `${x.label} ${x.value}`).join(' '),
          rows,
          style: {
            ...place,
            background: LEVEL_COLOR[cell.level],
            borderRadius: `${CELL_RADIUS_PX}px`,
          },
        })
      } else {
        out.push({ key: `cell-${c}-${r}`, aria: null, rows: [], style: place })
      }
    })
  })
  return out
})

const gridStyle = computed(() => ({
  gridTemplateColumns:
    `${HEATMAP_LABEL_COL_PX}px repeat(${ACTIVITY_WEEKS}, minmax(${HEATMAP_CELL_MIN_PX}px, 1fr))`,
  gridTemplateRows: `${HEATMAP_MONTH_LABEL_PX + HEATMAP_MONTH_GAP_PX}px repeat(7, auto)`,
  gap: `${HEATMAP_CELL_GAP_PX}px`,
}))
const legendSwatchStyle = {
  width: `${HEATMAP_CELL_MIN_PX}px`,
  height: `${HEATMAP_CELL_MIN_PX}px`,
  borderRadius: `${CELL_RADIUS_PX}px`,
} as const

/* ── 共享浮层(SILICON D1 契约;锚点 = 命中格真实 DOM)────────────── */

const shell = ref<HTMLElement | null>(null)
const active = ref<{ key: string, el: HTMLElement, rows: Array<{ label: string, value: string }> } | null>(null)
let lastPointerType = 'mouse'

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

function activate(
  event: PointerEvent | FocusEvent,
  key: string,
  rows: Array<{ label: string, value: string }>,
): void {
  if (event instanceof PointerEvent) lastPointerType = event.pointerType || 'mouse'
  const el = event.currentTarget as HTMLElement | null
  if (!el) return
  cancelClear()
  active.value = { key, el, rows }
}

function onGridLeave(event: PointerEvent): void {
  if ((event.pointerType || lastPointerType) === 'touch') return
  scheduleClear()
}

function onBlurOut(): void {
  cancelClear()
  active.value = null
}

function onDocPointerDown(event: PointerEvent): void {
  const el = event.target
  if (el instanceof Element && shell.value?.contains(el)) return
  active.value = null
}

watch(active, (on) => {
  document.removeEventListener('pointerdown', onDocPointerDown, true)
  if (on && lastPointerType === 'touch') {
    document.addEventListener('pointerdown', onDocPointerDown, true)
  }
})

onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onDocPointerDown, true)
  cancelClear()
})
</script>

<template>
  <div data-hscroll class="w-full overflow-x-auto">
    <div ref="shell" class="w-max min-w-full" @pointerleave="onGridLeave" @focusout="onBlurOut">
      <div
        data-testid="activity-content"
        class="grid"
        :style="gridStyle"
      >
        <!-- 月份刻度:一枚月份 = 跨 4 轨(两位数月份不可被单枚地板格切) -->
        <span
          v-for="ml in matrix.monthLabels"
          :key="`month-${ml.col}`"
          aria-hidden="true"
          class="whitespace-nowrap text-2xs leading-none text-muted-foreground"
          :style="{ gridColumn: `${ml.col + 2} / span ${MONTH_TICK_SPANS}`, gridRow: '1' }"
        >{{ monthLabel(ml.month) }}</span>
        <!-- 星期刻度列(列 1;行位与数据行同轨) -->
        <span
          v-for="tick in WEEKDAY_TICKS"
          :key="tick.key"
          aria-hidden="true"
          class="self-center text-right text-2xs leading-none text-muted-foreground"
          :style="{ gridColumn: '1', gridRow: `${tick.row + 2}` }"
        >{{ t(`usageHub.${tick.key}`) }}</span>
        <!-- 364 格:视觉与命中同元(纯 CSS;预计算 aria/浮层行/定位) -->
        <template v-for="cell in cells" :key="cell.key">
          <div
            v-if="cell.aria !== null"
            class="aspect-square w-full cursor-pointer focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-none"
            :style="cell.style"
            role="img"
            :aria-label="cell.aria"
            tabindex="0"
            @pointerenter="activate($event, cell.key, cell.rows)"
            @focus="activate($event, cell.key, cell.rows)"
          />
          <div
            v-else
            class="aspect-square w-full bg-transparent"
            :style="cell.style"
          />
        </template>
      </div>

      <!-- 图例:5 档色阶样本(少 → 多;与格同色卡) -->
      <div class="mt-3 flex items-center justify-end gap-1.5">
        <span class="text-2xs text-muted-foreground">{{ t('usageHub.activityLess') }}</span>
        <span
          v-for="lvl in LEGEND_LEVELS"
          :key="lvl"
          data-testid="activity-legend-swatch"
          :data-level="lvl"
          :style="[legendSwatchStyle, { background: LEVEL_COLOR[lvl] }]"
        />
        <span class="text-2xs text-muted-foreground">{{ t('usageHub.activityMore') }}</span>
      </div>

      <!-- 共享浮层唯一实例(SILICON D1;锚点 = 当前格真实 DOM) -->
      <AppTooltip
        v-if="active"
        :open="true"
        :anchor-el="active.el"
        :interactive="false"
        content-class="min-w-40 p-2 text-xs"
      >
        <span class="sr-only" aria-hidden="true" />
        <template #content>
          <div class="flex flex-col gap-1">
            <KvRow
              v-for="row in active.rows"
              :key="row.label"
              :label="row.label"
            >
              <span class="font-mono tabular-nums">{{ row.value }}</span>
            </KvRow>
          </div>
        </template>
      </AppTooltip>
    </div>
  </div>
</template>
