<script setup lang="ts">
/**
 * 省略截断 + 真溢出才提示(HORIZON_V1 D2;业主要求②⑧)。
 * 固定布局列内 min-w-0 truncate;仅当 scrollWidth > clientWidth(真被截断)
 * 才启用提示,悬停呈完整原文。ResizeObserver 兜底视口/数据变化后重判。
 *
 * OBSIDIAN_V2 D9(要求⑪):提示本体改吃 AppTooltip ⇒ 触屏可轻点调出,且不再自带
 * Provider(旧版每格一个 Provider,skipDelay 失效致掠过即灭);开合改 `disabled`
 * 控制而非 `v-if` 摘除内容(旧形态在测量落定前后会挂载/卸载浮层 = 忽隐空壳)。
 */
import { onBeforeUnmount, onMounted, ref, useAttrs, watch } from 'vue'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { TRUNCATION_MEASURE_CHUNK, TRUNCATION_MEASURE_QUIET_MS } from '@/lib/float'

/**
 * RHODIUM_V1 D8(不变量 V60)+ OSMIUM_V1 D1(业主要求① · V64):
 * 同类元素的 ResizeObserver 全站 ≤1 实例,**且回调内零布局读取**。
 *
 * 旧形态(RHODIUM 第一轮)已是单例,但回调仍逐条 `measure()` —— 单例只解决了
 * 「400 个观察器」,没解决「每帧 400 次强制同步布局」:侧栏宽度过渡 200ms ≈ 12 帧,
 * 每帧投递数百条目 ⇒ 每帧数百次 `scrollWidth/clientWidth` 读 = 业主所见折叠掉帧。
 * 现形态:回调只把目标入队,`TRUNCATION_MEASURE_QUIET_MS`(单源于 `lib/float.ts`,
 * spec 按同一枚常量推进定时器)静默窗后**一趟批量测**
 * (读之前无任何写 ⇒ 整趟只触发一次布局计算)。
 * 正确性来自**逐事件重置计时器**(最后一次变更之后才读),而非窗长与某过渡时长的
 * 大小关系 —— RUTHENIUM_V1 D6 已删除侧栏宽度过渡(布局一次到位),旧注释
 * 「静默窗 > 200ms 过渡」的机制描述随之失真,此处按真机制改写(常量 120ms 不变)。
 */
const measureOf = new WeakMap<Element, () => void>()
const pending = new Set<Element>()
let quiet: ReturnType<typeof setTimeout> | null = null
let shared: ResizeObserver | null = null
let fontsReady: Promise<unknown> | null = null

function flushPending(): void {
  quiet = null
  const nodes = [...pending]
  pending.clear()
  // OSMIUM D1(V64):按帧切片,900 格不再挤成一个 189ms 独占任务
  let i = 0
  const step = (): void => {
    const end = Math.min(nodes.length, i + TRUNCATION_MEASURE_CHUNK)
    for (; i < end; i += 1) {
      const node = nodes[i]
      if (node) measureOf.get(node)?.()
    }
    if (i < nodes.length) requestAnimationFrame(step)
  }
  step()
}

function enqueue(node: Element): void {
  pending.add(node)
  if (quiet !== null) clearTimeout(quiet)
  quiet = setTimeout(flushPending, TRUNCATION_MEASURE_QUIET_MS)
}

function observeTruncation(node: Element, onMeasure: () => void): () => void {
  shared ??= new ResizeObserver((entries) => {
    for (const entry of entries) enqueue(entry.target)
  })
  measureOf.set(node, onMeasure)
  shared.observe(node)
  return () => {
    measureOf.delete(node)
    pending.delete(node)
    shared?.unobserve(node)
  }
}

/** 字体就绪只需一次决议;每个实例再 `.then` 一次即无谓微任务链 */
function whenFontsReady(node: Element): void {
  fontsReady ??= document.fonts?.ready ?? Promise.resolve()
  void fontsReady.then(() => enqueue(node))
}

/** 调用点的 class/style 归**文本节点**本身(浮层宿主是 AppTooltip,不该被塞进 Tooltip 根) */
defineOptions({ inheritAttrs: false })
const attrs = useAttrs()

const props = defineProps<{
  /** 完整原文(截断时呈现) */
  text: string
  /** 单元格内多行截断时用 line-clamp */
  lines?: number
}>()

const el = ref<HTMLElement | null>(null)
const truncated = ref(false)

let unobserve: (() => void) | null = null

function measure(): void {
  const node = el.value
  if (!node) return
  truncated.value = node.scrollWidth > node.clientWidth + 1
    || (props.lines ? node.scrollHeight > node.clientHeight + 1 : false)
}

onMounted(() => {
  measure()
  const node = el.value
  if (node) {
    unobserve = observeTruncation(node, measure)
    // CLARITY D8(T-10):webfont 到位后字形宽度会变(Inter Variable 异步加载),
    // 仅 mount 即测会把「后来才被截断」的格子误判为未截断 ⇒ 该有提示的不给提示。
    whenFontsReady(node)
  }
})

onBeforeUnmount(() => unobserve?.())

watch(() => props.text, () => {
  // 文本替换后排版要下一帧才稳定:与尺寸变化共用同一条批处理腿(静默窗即排版余量),
  // 不再各实例自排双 rAF(OSMIUM D1)
  if (el.value) enqueue(el.value)
})
</script>

<template>
  <AppTooltip
    :label="props.text"
    :disabled="!truncated"
    content-class="max-w-80 break-all"
  >
    <span
      ref="el"
      v-bind="attrs"
      :class="lines ? 'min-w-0' : 'block min-w-0 truncate'"
      :style="lines ? { display: '-webkit-box', WebkitLineClamp: lines, WebkitBoxOrient: 'vertical', overflow: 'hidden' } : undefined"
    >{{ text }}</span>
  </AppTooltip>
</template>
