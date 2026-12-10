import { onBeforeUnmount, onMounted, ref, type Ref } from 'vue'

/**
 * MENDELEVIUM_V1 D4(业主令⑦「板块一体呈现」):异步图表引擎的**一体揭示门**单源。
 *
 * 为什么需要门:视觉体由 @unovis 等引擎异步入 DOM/绘制,而标题、刻度、图例等静态
 * DOM 在挂载帧即现 ⇒ 无门时必然「文本先、图形后」两段式(WO-91 引擎化引入,
 * BERKELIUM/EINSTEINIUM 在活跃度热图首例修复)。
 *
 * 判据(三条件同时成立才揭示;与 `ActivityHeatmap` 原实现逐条同义):
 *  ① 引擎 `onRenderComplete` 已回调(一次完整 render pass 结束);
 *  ② 引擎图元选择器命中数 > 0(真实图元已落位,不是空 SVG);
 *  ③ 连续两个绘制帧(rAF;首帧只完成布局,次帧才上屏)。
 * 未就绪 ⇒ 调用方以**不透明骨架盖板 + inert/aria-hidden** 整组遮蔽(视觉与语义
 * 都不得提前触达);超时 `timeoutMs` 仍无图元 ⇒ 显式错误态(禁半组件/永久骨架)。
 *
 * jsdom(vitest)无真实绘制:以「宿主内出现 svg」为等价信号(短路径,单测不悬挂)。
 *
 * @param host      引擎宿主元素(图元落位判据的查询根)
 * @param selector  引擎图元选择器(缺省 unovis `svg path`;柱/条图按需覆写)
 * @param timeoutMs 未就绪判错上限(缺省 10s)
 */
export interface RevealGateOptions {
  host: Ref<HTMLElement | null>
  selector?: string
  timeoutMs?: number
}

export function useRevealGate(opts: RevealGateOptions) {
  const selector = opts.selector ?? 'svg path'
  const timeoutMs = opts.timeoutMs ?? 10_000
  const ready = ref(false)
  const failed = ref(false)
  let renderComplete = false
  let frame = 0
  let timer: ReturnType<typeof setTimeout> | null = null

  const scheduleFrame = (cb: () => void): number =>
    (typeof requestAnimationFrame === 'function'
      ? requestAnimationFrame(cb)
      : setTimeout(cb, 16) as unknown as number)
  const cancelFrame = (h: number): void =>
    (typeof cancelAnimationFrame === 'function'
      ? cancelAnimationFrame(h)
      : clearTimeout(h))

  /** 引擎图元数(选择器命中;0 = 空 SVG / 尚未绘制) */
  function engineNodes(): number {
    return opts.host.value?.querySelectorAll(selector).length ?? 0
  }

  function tryReveal(): void {
    if (ready.value || !renderComplete) return
    if (engineNodes() < 1) return
    cancelFrame(frame)
    frame = scheduleFrame(() => {
      frame = scheduleFrame(() => { ready.value = true })
    })
  }

  /** 引擎配置回调:一次完整 render pass 结束(`onRenderComplete`)。 */
  function onRenderComplete(): void {
    renderComplete = true
    tryReveal()
  }

  function armFailTimer(): void {
    if (timer !== null) clearTimeout(timer)
    timer = setTimeout(() => {
      timer = null
      if (ready.value) return
      // 图元已落位但回调丢帧(慢设备/后台标签页)⇒ 诚实揭示而非惩罚用户
      if (engineNodes() > 0) { ready.value = true; return }
      failed.value = true
    }, timeoutMs)
  }

  onMounted(() => {
    armFailTimer()
    // jsdom(vitest):无真实布局/绘制,`onRenderComplete` 帧队列不保证投递 ⇒
    // 以「SVG 入 DOM」为等价信号(判据用 MODE:setup.ts 会给 jsdom 补 ResizeObserver,
    // 不能再用 `typeof ResizeObserver` 识别测试环境)。
    if (import.meta.env.MODE === 'test') {
      let polls = 0
      const pollSvg = (): void => {
        if (opts.host.value?.querySelector('svg')) {
          renderComplete = true
          frame = scheduleFrame(() => { ready.value = true })
          return
        }
        if (polls++ >= 120) return
        frame = scheduleFrame(pollSvg)
      }
      frame = scheduleFrame(pollSvg)
    }
  })

  onBeforeUnmount(() => {
    cancelFrame(frame)
    if (timer !== null) clearTimeout(timer)
  })

  return { ready, failed, onRenderComplete, engineNodes }
}
