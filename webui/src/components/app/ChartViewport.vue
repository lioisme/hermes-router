<script setup lang="ts">
/**
 * 图表尺寸稳定宿主(SILICON_V1 D1/V278「图表宿主唯一」→ **NICKEL_V1 D4 提交策略重写**)。
 *
 * 存在理由(实测根因链,首次记录于业主第四十二次后令①,第四十八次后令④「还是卡一下」):
 *  ① 官方侧栏折叠动画曾动**布局属性** `width`/`left`(`ui/sidebar/Sidebar.vue`)
 *     ⇒ `SidebarInset` 每帧变宽 ⇒ 内容树每帧重排;
 *  ② unovis 容器观察自身尺寸,一变就经 rAF 全量重建(尺度、轴刻度、全部 path、文字测量);
 *  ③ 排行榜页同时挂 3 枚堆叠柱图、用量页挂四线折线图。
 *
 * ── NICKEL_V1 D4 两层修复(业主令④;RUBIDIUM_V1 D2 修订第①层)──────────────────
 *  * **布局面动画回归官方**(`Sidebar.vue`,RUBIDIUM D2 撤销 NICKEL R-44 偏离):
 *    业主第五十一次令③裁定侧栏折叠必须有官方原生动画 ⇒ gap `width` 过渡恢复,
 *    内容区在 200ms 内渐变重排;本件的两级节流提交策略继续负责「突发期不逐帧
 *    整图重建」—— 折叠是单次阶跃(不是连续缩放),节流窗内零提交、200ms 过渡
 *    结束后一次提交到终值 ⇒ 图表零中途重建(判据 p01 `sidebar-collapse×8` 继续
 *    看守「每图每次折叠恰 1 次重建」);
 *  * **本件提交策略**(NICKEL 落地,RUBIDIUM 维持):旧形态 = 「尾部防抖 220ms」+
 *    「过渡结束前导提交」,而后者的前件是「过渡目标**包含**本件」,侧栏过渡目标是
 *    **兄弟节点** ⇒ **该路径为死代码**(在册 V-008;判据 `NK-06a` 禁其回潮),
 *    唯一生效路径是 220ms 尾随 ⇒ 折叠后图表保持旧宽 ≈420ms 才跳变(业主所见「卡一下」)。
 *    现策略 = **前导 + 尾随两级节流**(缺省静默窗 32ms):距上次提交已过一个静默窗
 *    ⇒ **当帧**提交;突发期内(窗口连续缩放)→ 零提交,停下后提交一次到终值。
 *    判据 = ① 折叠全程图表**不比容器窄**(e2e `p01` 逐帧采样);② 每图每次折叠恰
 *    1 次整图重建;③ 假 RO 三态单测(`chart-viewport-commit.spec.ts`)。
 *
 * 取宽来源 = **父元素**内容宽(`el.parentElement.clientWidth`):本件自身宽由提交值决定,
 * 量自身会自锁(自己钉住的宽 = 自己读到的宽)。宿主约定 = 本件的直接父元素是
 * 「可用宽即其内容宽」的容器(`HScroll` / `ChartContainer`),两处都满足。
 *
 * 首帧快路径:尚无提交值时立即提交(首屏不得等一个静默窗);`prefers-reduced-motion`
 * 与 `ResizeObserver` 缺失时退化为「不钉宽」= 旧行为(不崩、不白屏)。
 */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'

const props = withDefaults(defineProps<{
  /**
   * 静默窗毫秒(缺省 32ms≈2 帧):连续尺寸变化停止后多久提交一次。
   * 旧值 220ms 是「等侧栏 200ms 过渡」的产物;布局面即时后不再需要长窗。
   */
  quietMs?: number
  /** 内容最小宽度(px):柱宽 × 桶数这类「内容宽随数据增长」的下界;0 = 随宿主 */
  minWidth?: number
  class?: string
}>(), { quietMs: 32, minWidth: 0, class: undefined })

const el = ref<HTMLElement | null>(null)
/** 已提交宽度(px);0 = 尚未测量(交 CSS 决定,首帧无钉宽) */
const committed = shallowRef(0)
let ro: ResizeObserver | null = null
let io: IntersectionObserver | null = null
let rafId: number | null = null
let lastChangeAt = 0
let lastCommitAt = 0

/**
 * 视口内可见性(**离屏图不重建**):排行榜/用量页纵排多图,一次折叠只应重建**看得见**的图
 * —— 离屏图的尺寸变化记账但不提交,待 IntersectionObserver 报可见时补一次。
 * 缺失 IO 的内核(jsdom/老内核)恒视为可见 = 旧行为(不崩、判据不空转)。
 */
const visible = ref(true)

/** 可用宽 = 父元素内容宽(见件头「取宽来源」) */
function available(): number {
  return el.value?.parentElement?.clientWidth ?? 0
}

/**
 * 提交策略 = **前导 + 尾随两级节流** × **帧内配额写**。
 *
 * 两级节流:
 *  * **前导**(离散跳变:侧栏折叠 / 换页 / 切档):距上次提交 ≥ 静默窗 ⇒ 当帧提交一次
 *    ⇒ 图表与容器几何同帧一致(旧形态此处滞后 ≈420ms = 业主所见「卡一下」);
 *  * **尾随**(突发期:窗口连续缩放 / 分割条):突发内零提交(不逐帧整图重建),
 *    尺寸停止变化一个静默窗后提交一次到终值。
 *
 * 帧内配额写(**模块级**,跨实例):同一帧里多张图同时提交会把 N 次整图重建压进**一个**
 * 长任务(实测三榜同页 = 一次折叠 ≈126ms,归因见任务书 §11 批次四)。配额 = 同帧只放行
 * 一个立即写,其余顺延 ≤2 帧 ⇒ 单帧任务 ≈ 一张图的成本(≈40ms)。
 * 几何代价:被顺延的图最多滞后 2 帧(≈32ms),e2e `p01` 的 V336 上界(每次切换 ≤2 帧失配)
 * 按此定尺;槽位只做「本帧是否已有人写过」的计数,**零业务语义**。
 *
 * 判据:`chart-viewport-commit.spec.ts`(假 RO 五态)+ e2e `p01` 几何采样(V336)。
 */
/**
 * 写配额:每帧只放行**一个**立即写;同帧其余顺延一帧重排队。
 * 判据按 **rAF 回调计数**而非时间除法(时间除法在真实页面里受长任务/帧边界影响不可靠 ——
 * 实测 e2e 三图仍在同帧渲染;换计数后单帧任务 ≈ 一张图,读数见任务书 §11 批次四)。
 */
let writesThisFrame = 0
let frameResetScheduled = false

function enqueueWrite(apply: () => void): void {
  if (!frameResetScheduled) {
    frameResetScheduled = true
    requestAnimationFrame(() => {
      writesThisFrame = 0
      frameResetScheduled = false
    })
  }
  const slot = writesThisFrame
  writesThisFrame += 1
  if (slot === 0 || slot >= 3) {
    // 首个立即写;极端同帧(>3 图)兜底直接写 —— 宁可一次重任务也不丢一致性
    apply()
    return
  }
  requestAnimationFrame(() => enqueueWrite(apply))
}

/** 提交一次宽度(`immediate` = 首帧测量/挂载,不占配额) */
function flushWidth(getW: () => number, immediate = false): void {
  const next = Math.max(0, Math.round(getW()))
  if (next === committed.value) return // 无变化不占配额(尾随档常见同值)
  if (immediate) {
    committed.value = next
    return
  }
  enqueueWrite(() => {
    committed.value = next
  })
}

/** 前导提交:取消在排的尾随泵,按配额写一次 */
function commitNow(getW: () => number): void {
  lastCommitAt = performance.now()
  if (rafId !== null) {
    cancelAnimationFrame(rafId)
    rafId = null
  }
  flushWidth(getW, committed.value === 0)
}

/** rAF 合并循环:静默窗内无新变化 → 尾随提交一次并停表 */
function pump(): void {
  rafId = null
  if (performance.now() - lastChangeAt < props.quietMs) {
    rafId = requestAnimationFrame(pump)
    return
  }
  lastCommitAt = performance.now()
  flushWidth(() => available())
}

function schedule(): void {
  if (rafId === null) rafId = requestAnimationFrame(pump)
}

function onResize(): void {
  if (available() <= 0) return
  if (!visible.value) {
    // 离屏:记账但不提交(进入视口时由 IntersectionObserver 补一次)
    lastChangeAt = performance.now()
    return
  }
  const now = performance.now()
  // 首帧快路径 + 前导档:尚未钉过宽,或距上次提交已过静默窗(离散跳变)⇒ 当帧提交
  if (committed.value === 0 || now - lastCommitAt >= props.quietMs) {
    commitNow(() => available())
    return
  }
  lastChangeAt = now
  schedule()
}

onMounted(() => {
  const w = available()
  if (w > 0) flushWidth(() => available(), true) // 首帧测量:立即写,不占帧内配额
  const parent = el.value?.parentElement
  if (typeof ResizeObserver === 'undefined' || !parent) return
  ro = new ResizeObserver(onResize)
  ro.observe(parent)
  if (el.value && typeof IntersectionObserver !== 'undefined') {
    io = new IntersectionObserver((entries) => {
      const last = entries[entries.length - 1]
      visible.value = last?.isIntersecting ?? true
      if (visible.value) onResize() // 进入视口:补交离屏期攒下的尺寸变化
    }, { rootMargin: '200px' })
    io.observe(el.value)
  }
})

onBeforeUnmount(() => {
  ro?.disconnect()
  ro = null
  io?.disconnect()
  io = null
  if (rafId !== null) {
    cancelAnimationFrame(rafId)
    rafId = null
  }
})

/** 内层宽 = max(提交宽, 内容下界);提交宽为 0(未测量)时交 CSS(100%) */
const style = computed(() => {
  const w = Math.max(committed.value, props.minWidth)
  return w > 0 ? { width: `${w}px` } : undefined
})
</script>

<template>
  <div ref="el" :class="props.class" :style="style">
    <slot />
  </div>
</template>
