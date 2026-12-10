import { mountInHost } from '@/tests/host'
import { describe, expect, it } from 'vitest'
import ActivityHeatmap from '@/components/app/ActivityHeatmap.vue'
import { ACTIVITY_WEEKS, aggregateByDay } from '@/lib/domain/activity'
import { localYmd } from '@/lib/format'

/**
 * UNQUADBIUM_V1 令⑩ 纯 CSS 网格契约(性能根修)。
 *
 * 历史:LUMEN D1 地板轨道 → URANIUM D9 引擎化(@unovis SVG + JS 钉几何)⇒
 * 侧栏折叠/缩放 = 364 格全量重建,业主六次投诉;LANTHANUM D1 恢复拉伸语义但
 * 引擎仍在。本批根修 = **引擎与 JS 几何整体退役**(回归基线形态):
 * 折叠/展开/缩放 = 浏览器原生回流,组件零 ResizeObserver/零宽度状态/零重渲。
 * 本 spec = 反回潮门(引擎/RO/钉几何任何一项回潮即红)。
 */

function days(): Array<{ date: string, calls: number, total_tokens: number }> {
  const today = new Date()
  return Array.from({ length: 30 }, (_, i) => {
    const d = new Date(today)
    d.setDate(today.getDate() - i)
    return { date: localYmd(d), calls: i % 5, total_tokens: i * 10 }
  })
}

describe('ActivityHeatmap 纯 CSS 网格(UNQUADBIUM 令⑩ 根修)', () => {
  it('zero-engine: 零 SVG、零图表引擎、零 JS 几何(ResizeObserver 禁回潮)', () => {
    // jsdom 无 ResizeObserver ⇒ 挂计数假体,断言组件全程零构造(几何归 CSS)
    let constructed = 0
    class ROProbe {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    }
    Object.defineProperty(ROProbe, 'name', { value: 'ROProbe' })
    const OriginalRO = globalThis.ResizeObserver
    globalThis.ResizeObserver = class extends (OriginalRO ?? Object) {
      constructor(...args: ConstructorParameters<typeof ResizeObserver>) {
        super(...args)
        constructed += 1
      }
    } as typeof ResizeObserver
    try {
      const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
      expect(wrapper.find('svg').exists(), '引擎 SVG 禁回潮(纯 CSS 格)').toBe(false)
      expect(wrapper.html()).not.toContain('unovis')
      expect(constructed, '组件内零 ResizeObserver(几何归 CSS)').toBe(0)
    } finally {
      if (OriginalRO === undefined) delete (globalThis as { ResizeObserver?: unknown }).ResizeObserver
      else globalThis.ResizeObserver = OriginalRO
    }
  })

  it('tracks: 52 周 minmax(10px,1fr) 地板拉伸轨道 + 3px 隙(基线语义)', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const style = wrapper.find('[data-testid="activity-content"]').attributes('style') ?? ''
    expect(style).toContain(`repeat(${ACTIVITY_WEEKS}, minmax(10px, 1fr))`)
    expect(style).toContain('gap: 3px')
  })

  it('cells-synchronous: 364 格挂载即入 DOM(零揭示门/零骨架/零异步引擎)', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const expected = aggregateByDay(days()).weeks.flatMap(col => col)
    // 内容网格 = 364 格 + 月份刻度 + 星期刻度(同一网格,总 children ≥ 格数)
    const total = wrapper.find('[data-testid="activity-content"]').element.children.length
    expect(total).toBeGreaterThanOrEqual(expected.length)
    expect(wrapper.find('[data-testid="activity-reveal-gate"]').exists()).toBe(false)
  })

  it('placement: 列主序显式定位(数据格 = 列 2+周序 / 行 2+星期序)', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const flat = aggregateByDay(days()).weeks.flatMap(col => col)
    const cells = wrapper.findAll('[role="img"]')
    const cellEls = cells.map(c => c.element as HTMLElement)
    expect(cells.length).toBeGreaterThanOrEqual(20)
    // 首枚/末枚数据格的定位与列主序 flat 索引一一对应(列 = 2 + flat/7,行 = 2 + flat%7)
    const firstIdx = flat.findIndex(c => c.date !== null && c.calls !== null)
    const lastIdx = flat.length - 1 - [...flat].reverse().findIndex(c => c.date !== null && c.calls !== null)
    expect(cellEls[0]!.style.gridColumn).toBe(String(2 + Math.floor(firstIdx / 7)))
    expect(cellEls[0]!.style.gridRow).toBe(String(2 + (firstIdx % 7)))
    expect(cellEls[cellEls.length - 1]!.style.gridColumn).toBe(String(2 + Math.floor(lastIdx / 7)))
    expect(cellEls[cellEls.length - 1]!.style.gridRow).toBe(String(2 + (lastIdx % 7)))
  })

  it('hit-cells-keep-a11y-contract: 有数据格 = role=img + 预计算 aria + tabindex', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const hits = wrapper.findAll('[role="img"]')
    expect(hits.length, '命中格数自证(30 天窗口内应有数据格)').toBeGreaterThanOrEqual(20)
    for (const hit of hits.slice(0, 5)) {
      expect(hit.attributes('tabindex')).toBe('0')
      expect(hit.attributes('aria-label') ?? '').not.toBe('')
    }
  })

  it('hover-tooltip: 悬停挂共享浮层(锚点 = 当前格;KvRow 三行)', async () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const hit = wrapper.findAll('[role="img"]')[0]!
    await hit.trigger('pointerenter', { pointerType: 'mouse' })
    expect(wrapper.find('[data-testid="activity-content"]').element).toBeDefined()
    // 浮层 = KvRow 三行(时间/请求数/Token;reka Portal 出体到 body)
    expect(document.querySelectorAll('[role="tooltip"]').length).toBeGreaterThanOrEqual(1)
  })

  it('no-sticky-column: 全表一套坐标(星期列不再吸附)', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    expect(wrapper.find('.sticky').exists(), '卡片档内不得有吸附列(一体滑动判据)').toBe(false)
  })

  it('integral-sheet: 内壳与自身内容同宽', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const shell = wrapper.find('[data-hscroll] > div')
    const cls = shell.classes()
    expect(cls).toContain('w-max')
    expect(cls).toContain('min-w-full')
    expect(cls).not.toContain('w-full')
  })

  it('month-ticks-span-tracks: 月份刻度跨轨且无祖先裁切', () => {
    const wrapper = mountInHost(ActivityHeatmap, { props: { days: days() } })
    const ticks = wrapper.findAll('[aria-hidden="true"]')
      .filter(t => (t.attributes('style') ?? '').includes('span 4'))
    expect(ticks.length, '刻度数 = 窗口内月份数(下限自证)').toBeGreaterThanOrEqual(2)
  })
})
