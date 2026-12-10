/**
 * BROMINE_V1 D4（第八十二次业主令①；ADR-BR-03）—— UptimeBars 单测。
 *
 * 判据：
 *  * 30 根日桶 + 第六态（unknown）矮条；`data-state` 直出服务端四态；
 *  * **零阈值**：组件源码不含 0.99 / 0.90 / 20 一类判定常数；
 *  * 失败态不伪造绿条（error 分支可重试）；加载态给骨架；
 *  * 汇总 = 服务端 `summary.uptime_ratio`（本地零算术），sr-only 逐日可听。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { flushPromises } from '@vue/test-utils'
import { nextTick } from 'vue'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import UptimeBars from '@/components/app/UptimeBars.vue'
import type { UptimeBucketDto, UptimeSummaryDto } from '@/api'

function bucket(date: string, state: UptimeBucketDto['state']): UptimeBucketDto {
  return { date, calls: state === 'unknown' ? 0 : 100, success_rate: state === 'healthy' ? 1 : 0.5, state }
}

// UNTRIHEXIUM_V1 令⑨:summary 键粒度中性(healthy/observed)
const summary: UptimeSummaryDto = {
  healthy: 28,
  flapping: 1,
  down: 1,
  unknown: 0,
  observed: 30,
  uptime_ratio: 28 / 30,
}

const buckets = [
  ...Array.from({ length: 27 }, (_, i) => bucket(`2026-10-${String(i + 1).padStart(2, '0')}`, 'healthy')),
  bucket('2026-10-28', 'flapping'),
  bucket('2026-10-29', 'down'),
  bucket('2026-10-30', 'unknown'),
]

afterEach(() => {
  document.body.innerHTML = ''
})

describe('UptimeBars（BROMINE_V1 D4；令①）', () => {
  it('一体呈现门:引擎揭示前条轨 = 骨架,揭示后 gate 撤除(MENDELEVIUM D4 令⑦)', async () => {
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    // 挂载帧:门在场(骨架条),命中层随引擎同帧(不可见态)
    expect(wrapper.find('[data-testid="uptime-reveal-gate"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="uptime-bars"]').attributes('data-content-ready')).toBe('false')
    await vi.waitFor(() => {
      expect(wrapper.find('[data-testid="uptime-reveal-gate"]').exists()).toBe(false)
    }, { timeout: 2000 })
    expect(wrapper.get('[data-testid="uptime-bars"]').attributes('data-content-ready')).toBe('true')
  })

  it('30 根日桶直出四态；四态 + 缺桶同高（unknown 不矮、不铺绿）', () => {
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    const bars = wrapper.findAll('[data-testid="uptime-bar"]')
    expect(bars).toHaveLength(30)
    expect(bars.filter(b => b.attributes('data-state') === 'healthy')).toHaveLength(27)
    expect(bars[27]!.attributes('data-state')).toBe('flapping')
    expect(bars[28]!.attributes('data-state')).toBe('down')
    expect(bars[29]!.attributes('data-state')).toBe('unknown')
    // URANIUM D9:视觉体引擎化后,「四态同高」由命中层同 class + 引擎固定高度承载
    const cls = new Set(bars.map(b => b.classes().join(' ')))
    expect(cls.size, '四态/缺桶必须同高(同 class)').toBe(1)
    for (const bar of bars) expect(bar.classes(), '四态同高').toContain('h-full')
    expect(wrapper.get('[data-testid="uptime-bars"]').attributes('data-buckets')).toBe('30')
  })

  it('条轨零文本；汇总只入 aria-label（服务端 summary 单源）', () => {
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    expect(wrapper.find('[data-testid="uptime-summary"]').exists()).toBe(false)
    expect(wrapper.find('.uptime-summary').exists()).toBe(false)
    const root = wrapper.get('[data-testid="uptime-bars"]')
    expect(root.attributes('aria-label')).toContain('%')
    const track = root.element.querySelector('[aria-hidden="true"]')
    expect(track?.textContent?.trim(), '可视条轨内不得有文本').toBe('')
    const src = readFileSync(resolve(process.cwd(), 'src/components/app/UptimeBars.vue'), 'utf8')
    expect(src, '阈值单源在服务端 catalog.rs::day_status').not.toMatch(/(0\.99|0\.90|>=?\s*20\b)/)
    expect(src, '禁 0×0 合成锚').not.toContain('size-0')
  })

  it('逐桶浮层锚定当前真实条，内容 = 该桶日期/状态/样本/成功率', async () => {
    vi.useFakeTimers()
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    const bar = wrapper.findAll('[data-testid="uptime-bar"]')[28]!
    await bar.trigger('pointerenter', { pointerType: 'mouse' })
    await nextTick()
    await flushPromises()
    vi.useRealTimers()
    const nodes = [...document.body.querySelectorAll('[data-slot="tooltip-content"]')]
    const text = (nodes[nodes.length - 1]?.textContent ?? '')
    expect(text).toContain('2026-10-29')
    expect(text).toContain(t('models.statusDown'))
    expect(text).toContain('100')
    expect(wrapper.html()).toContain('data-state="unknown"')
  })

  it('跨桶移动不重挂浮层(AMERICIUM D7 令⑦):同一节点、内容随桶更新', async () => {
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    const bars = wrapper.findAll('[data-testid="uptime-bar"]')
    await bars[28]!.trigger('pointerenter', { pointerType: 'mouse' })
    await nextTick()
    await flushPromises()
    const first = document.body.querySelector('[data-slot="tooltip-content"]')
    expect(first).not.toBeNull()
    expect(first?.textContent).toContain('2026-10-29')
    await bars[27]!.trigger('pointerenter', { pointerType: 'mouse' })
    await nextTick()
    await flushPromises()
    const nodes = [...document.body.querySelectorAll('[data-slot="tooltip-content"]')]
    expect(nodes).toHaveLength(1)
    expect(nodes[0]).toBe(first)
    expect(nodes[0]?.textContent).toContain('2026-10-28')
    wrapper.unmount()
    document.body.innerHTML = ''
  })

  it('错误态诚实失败：显式错误条零重试钮，不渲染绿条（UNTRITRIUM 批2 令⑦）', async () => {
    const wrapper = mountInHost(UptimeBars, { props: { error: true, windowText: '近 30 天' } })
    expect(wrapper.find('[data-testid="uptime-bar"]').exists()).toBe(false)
    // 非交互错误文案;零可点重试 affordance,零 retry 事件
    expect(wrapper.find('[data-testid="uptime-error"]').exists()).toBe(true)
    await wrapper.get('[data-testid="uptime-error"]').trigger('click')
    await flushPromises()
    expect(wrapper.findComponent(UptimeBars).emitted('retry')).toBeUndefined()
    expect(wrapper.text()).toContain(t('models.uptimeError'))
    wrapper.unmount()
  })

  it('随行同帧:挂载即渲染引擎,零视口门/零占位(BERKELIUM D7 令⑥;defer 退役)', async () => {
    // 旧形态(AMERICIUM D11 + CURIUM D2)在视口外只渲染占位、滚动进入才挂引擎 ——
    // 业主判为「滑动时懒加载太割裂」。现契约:引擎随行渲染,无 deferred 占位。
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    await nextTick()
    await flushPromises()
    expect(wrapper.find('[data-testid="uptime-bars-deferred"]').exists(), '占位形态应已物理退役').toBe(false)
    expect(wrapper.find('[data-testid="uptime-bar"]').exists(), '命中层随行渲染').toBe(true)
    expect(wrapper.get('[data-testid="uptime-bars"]').attributes('aria-label')).toBeTruthy()
    expect(wrapper.html()).toContain('2026-10-01')
    wrapper.unmount()
  })

  it('window-follows-uptime:桶数 = 服务端窗口真值(零本地回落;134次令⑨)', () => {
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary } })
    expect(wrapper.get('[data-testid="uptime-bars"]').attributes('data-buckets')).toBe(String(buckets.length))
    wrapper.unmount()
  })

  it('加载态给骨架条（不把「未加载」画成 unknown 绿/灰成品;134次令⑨:骨架数 = 真实桶数)', () => {
    // 首载(零数据):骨架 = 下限 1(旧 days=30 本地窗已退役,窗口真值只随服务端数据到)
    const first = mountInHost(UptimeBars, { props: { loading: true, windowText: '近 3 小时' } })
    expect(first.find('[data-testid="uptime-bar"]').exists()).toBe(false)
    expect(first.findAll('[data-slot="skeleton"]').length).toBe(1)
    first.unmount()
    // 刷新(已有 30 桶数据):骨架 = 桶数
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, loading: true, windowText: '近 30 天' } })
    expect(wrapper.find('[data-testid="uptime-bar"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-slot="skeleton"]').length).toBe(30)
  })

  it('a11y：整组一个 img 标签 + sr-only 逐日条目', () => {
    const wrapper = mountInHost(UptimeBars, { props: { buckets, summary, windowText: '近 30 天' } })
    const root = wrapper.get('[data-testid="uptime-bars"]')
    expect(root.attributes('role')).toBe('img')
    expect(root.attributes('aria-label')).toContain(t('models.uptimeNoData') === '' ? '' : '%')
    expect(wrapper.html()).toContain('2026-10-01')
    expect(vi.isMockFunction(mountInHost)).toBe(false)
  })
})
