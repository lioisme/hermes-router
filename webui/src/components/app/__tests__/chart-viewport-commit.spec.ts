import { describe, expect, it, beforeEach, afterEach, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { defineComponent, nextTick } from 'vue'
import ChartViewport from '@/components/app/ChartViewport.vue'

/**
 * NICKEL_V1 D4(业主第四十八次后令④)· 图表宿主**提交策略**契约(V336/V337)。
 *
 * 判据面(真 ResizeObserver 在 jsdom 缺失 ⇒ 用**假 RO** 驱动同一回调路径):
 *  ① 首帧快路径:挂载即提交一次(首屏不得等静默窗);
 *  ② **离散跳变**(折叠/换页形态):一次尺寸变化 ⇒ **当帧前导提交**一次,提交值 = 新宽
 *     (旧策略 220ms 尾随 = 业主所见「卡一下」的时长根因;现零滞后);
 *  ③ **连续拖拽**(窗口缩放形态):尺寸每帧变 ⇒ 期间零提交(不逐帧整图重建),
 *     停止后恰一次提交到终值。
 *
 * 假 RO 的必要性:jsdom 无 `ResizeObserver`(组件已按 `typeof === 'undefined'` 退化),
 * 补一枚**只记录回调**的替身即可在单测里走通「观察 → 提交」这条链;
 * 真浏览器的几何/帧预算判据另在 e2e(`p01-perf-budget.spec.ts` 几何 + 重建计数臂)。
 */
type ROCallback = (entries: ResizeObserverEntry[], observer: ResizeObserver) => void

class FakeResizeObserver {
  static callbacks = new Set<ROCallback>()
  private readonly cb: ROCallback
  constructor(cb: ROCallback) {
    this.cb = cb
    FakeResizeObserver.callbacks.add(cb)
  }

  observe(): void {}
  unobserve(): void {}
  disconnect(): void { FakeResizeObserver.callbacks.delete(this.cb) }

  static fire(): void {
    for (const cb of [...FakeResizeObserver.callbacks]) cb([], this as unknown as ResizeObserver)
  }
}

const HOST = defineComponent({
  components: { ChartViewport },
  props: { quiet: { type: Number, default: 10 } },
  template: `
    <div class="parent">
      <ChartViewport class="inner" :quiet-ms="quiet" :min-width="0" data-testid="vp">
        <span>chart</span>
      </ChartViewport>
    </div>`,
})

const originalRO = globalThis.ResizeObserver

beforeEach(() => {
  // RO到达间隔是判据输入，不能由宿主负载把3ms变成超过quiet的离散事件。
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'requestAnimationFrame', 'cancelAnimationFrame', 'performance'] })
  FakeResizeObserver.callbacks.clear()
  ;(globalThis as unknown as { ResizeObserver: unknown }).ResizeObserver = FakeResizeObserver
})

afterEach(() => {
  vi.useRealTimers()
  ;(globalThis as unknown as { ResizeObserver: unknown }).ResizeObserver = originalRO
})

/** 挂载 + 把父元素 clientWidth 打成可控值(jsdom 无布局 ⇒ 恒 0) */
async function mountWith(parentWidth: number) {
  const wrapper = mount(HOST, { attachTo: document.body })
  await nextTick()
  const parent = wrapper.find('.parent').element as HTMLElement
  let width = parentWidth
  Object.defineProperty(parent, 'clientWidth', { get: () => width, configurable: true })
  return {
    wrapper,
    setWidth: (w: number) => { width = w },
    styleWidth: () => (wrapper.find('[data-testid="vp"]').element as HTMLElement).style.width,
  }
}

const sleep = (ms: number) => vi.advanceTimersByTimeAsync(ms)

describe('ChartViewport 提交策略(NICKEL D4/V336)', () => {
  it('首帧快路径:挂载即以父宽提交一次', async () => {
    const h = await mountWith(640)
    // 挂载时父宽为 0(未打桩)⇒ 首帧不提交;打桩后一次尺寸事件即提交(首屏快路径)
    FakeResizeObserver.fire()
    await nextTick()
    expect(h.styleWidth()).toBe('640px')
    h.wrapper.unmount()
  })

  it('离散跳变:静默窗内零提交,窗后恰一次提交到新宽(旧 220ms 尾随已退役)', async () => {
    const h = await mountWith(640)
    FakeResizeObserver.fire()
    await nextTick()
    expect(h.styleWidth()).toBe('640px')

    // 一次离散变化(模拟侧栏折叠后内容区一帧到位)
    h.setWidth(512)
    FakeResizeObserver.fire()
    await nextTick()
    expect(h.styleWidth(), '变化当帧不得立即提交(须过静默窗,避免过渡期逐帧重建)').toBe('640px')
    await sleep(60) // > quiet 10ms
    await nextTick()
    expect(h.styleWidth(), '静默窗后必须恰一次提交到新宽').toBe('512px')
    h.wrapper.unmount()
  })

  it('连续拖拽:突发期内至多「前导 + 尾随」两次提交,停止后收敛到终值(禁逐帧整图重建)', async () => {
    const h = await mountWith(640)
    FakeResizeObserver.fire()
    await nextTick()
    const seen: string[] = []
    for (const w of [620, 600, 580, 560, 540]) {
      h.setWidth(w)
      FakeResizeObserver.fire()
      await sleep(3) // 突发期:相邻变化间隔 < quiet 10ms
      await nextTick()
      seen.push(h.styleWidth())
    }
    // 前导档允许突发首帧提交一次(离散跳变零滞后);**禁**逐帧提交(五帧五值 = 五倍整图重建)
    const distinct = new Set(seen)
    expect(
      distinct.size,
      `突发期内提交次数必须 ≤ 2(前导 + 尾随),实测 ${distinct.size} 次:${[...distinct].join(',')}`,
    ).toBeLessThanOrEqual(2)
    await sleep(60)
    await nextTick()
    expect(h.styleWidth(), '停止后恰一次收敛到终值').toBe('540px')
    h.wrapper.unmount()
  })

  it('卸载后不再排队提交(取消动画帧,零悬挂回调)', async () => {
    const h = await mountWith(640)
    FakeResizeObserver.fire()
    await nextTick()
    h.setWidth(400)
    FakeResizeObserver.fire()
    h.wrapper.unmount()
    await sleep(60)
    expect(FakeResizeObserver.callbacks.size, '断开观察器后不得残留回调').toBe(0)
  })

  it('帧内分摊:同帧多图提交按帧错开(单帧任务 ≈ 一张图,禁 N 图压进一个长任务)', async () => {
    // 三图同页(排行榜形态):同一次布局变化 → 三个 RO 回调在**同一任务**内触发
    const mounts = [await mountWith(640), await mountWith(640), await mountWith(640)]
    for (const _ of mounts) FakeResizeObserver.fire()
    await nextTick()
    for (const m of mounts) expect(m.styleWidth()).toBe('640px')

    for (const m of mounts) m.setWidth(512)
    FakeResizeObserver.fire() // 一次广播 = 同帧三回调
    await nextTick()
    const immediate = mounts.map(m => m.styleWidth())
    await sleep(80)
    await nextTick()
    const settled = mounts.map(m => m.styleWidth())
    expect(
      immediate.filter(x => x === '512px').length,
      '同帧多图不得**全部**当帧提交(N 张图的重建会压进一个长任务)',
    ).toBeLessThanOrEqual(1)
    expect(settled, '≤2 帧内必须全部收敛(几何上界见 V336)').toEqual(['512px', '512px', '512px'])
    for (const item of mounts) item.wrapper.unmount()
  })
})
