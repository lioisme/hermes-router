import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import StatCards from '@/components/app/StatCards.vue'

const AppTooltipStub = {
  name: 'AppTooltip',
  props: ['label'],
  template: '<div><slot /><slot name="content" /></div>',
}

const mountCards = (props: Record<string, unknown>) =>
  mount(StatCards, {
    props: props as never,
    global: { stubs: { AppTooltip: AppTooltipStub } },
  })

describe('StatCards 首载骨架', () => {
  it('骨架卡数 = skeletonCount,卡壳与真实卡同网格', () => {
    const w = mountCards({ items: [], loading: true, skeletonCount: 3 })
    expect(w.findAll('[data-testid="stat-card-skeleton"]')).toHaveLength(3)
    // 真实网格契约(2 列起步 / 最高 5 列)仍在同一根容器上。
    expect(w.find('.grid').classes()).toContain('grid-cols-2')
    expect(w.find('.grid').classes()).toContain('@5xl/main:grid-cols-5')
    w.unmount()
  })

  it('数据未到也按 items 数派生骨架;items 为空回退 5', () => {
    const real = [{ label: '请求数', value: '10' }]
    expect(
      mountCards({ items: real, loading: true }).findAll('[data-testid="stat-card-skeleton"]'),
    ).toHaveLength(1)
    expect(
      mountCards({ items: [], loading: true }).findAll('[data-testid="stat-card-skeleton"]'),
    ).toHaveLength(5)
  })

  it('loading=false 渲染真实卡与 hint', () => {
    const w = mountCards({
      items: [{ label: '请求数', value: '10', hint: '峰值 3' }],
      loading: false,
    })
    expect(w.findAll('[data-testid="stat-card-skeleton"]')).toHaveLength(0)
    expect(w.text()).toContain('请求数')
    expect(w.text()).toContain('10')
    expect(w.find('[data-testid="stat-hint"]').exists()).toBe(true)
    w.unmount()
  })
})
