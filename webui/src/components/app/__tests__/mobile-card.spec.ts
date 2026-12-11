import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import MobileCard from '../MobileCard.vue'
import MobileCardField from '../MobileCardField.vue'
import MobileCardList from '../MobileCardList.vue'

describe('MobileCardList', () => {
  it('rows 非空走默认槽，全列由调用方行模板决定', () => {
    const w = mount(MobileCardList, {
      props: { rows: [1] },
      slots: { default: '<div data-testid="row">x</div>' },
    })
    expect(w.find('[data-testid="mobile-card-list"]').exists()).toBe(true)
    expect(w.find('[data-testid="row"]').exists()).toBe(true)
  })

  it('loading 走骨架，不渲染行槽', () => {
    const w = mount(MobileCardList, {
      props: { rows: [], loading: true },
      slots: { default: '<div data-testid="row">x</div>' },
    })
    expect(w.find('[data-testid="mobile-card-list-loading"]').exists()).toBe(true)
    expect(w.find('[data-testid="row"]').exists()).toBe(false)
  })

  it('空行走 Empty', () => {
    const w = mount(MobileCardList, { props: { rows: [], emptyTitle: '暂无' } })
    expect(w.find('[data-testid="mobile-card-list-empty"]').exists()).toBe(true)
    expect(w.text()).toContain('暂无')
  })
})

describe('MobileCard + MobileCardField', () => {
  it('标题/徽标/字段/动作分槽渲染，关键值换行直出不省略', () => {
    const w = mount(MobileCard, {
      props: { title: '很长的模型名称不应被静默截断很长的模型名称不应被静默截断' },
      slots: {
        badge: '<span data-testid="badge">繁忙</span>',
        default: '<div class="grid grid-cols-2 gap-2"><span>费用</span></div>',
        actions: '<button>停用</button>',
      },
    })
    expect(w.text()).toContain('很长的模型名称不应被静默截断')
    expect(w.find('[data-testid="badge"]').exists()).toBe(true)
    expect(w.find('button').exists()).toBe(true)
  })

  it('field full 独占整行', () => {
    const w = mount(MobileCardField, { props: { label: '密钥', span: 'full' }, slots: { default: 'sk-xxxx' } })
    expect(w.classes()).toContain('col-span-2')
    expect(w.text()).toContain('密钥')
    expect(w.text()).toContain('sk-xxxx')
  })
})
