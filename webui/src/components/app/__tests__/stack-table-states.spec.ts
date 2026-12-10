import { mountInHost } from '@/tests/host'
import { describe, expect, it } from 'vitest'
import StackTable from '@/components/app/StackTable.vue'

/**
 * URANIUM_V1 D10(令⑪):StackTable 统一 empty/loading 槽 ——
 * 宿主声明式(`:empty` / `:loading`),默认渲染官方 Empty/Skeleton 习语;
 * 自定义槽可覆写。旧形态空态/骨架全靠调用方自觉 = 漂移根因。
 */
describe('StackTable 统一空态/骨架槽 (URANIUM D10 令⑪)', () => {
  it('loading ⇒ 官方 Skeleton 骨架(默认槽)', () => {
    const w = mountInHost(StackTable, { props: { loading: true } })
    expect(w.find('[data-slot="stack-table-loading"]').exists()).toBe(true)
    expect(w.findAll('[data-slot="stack-table-loading"] > *').length).toBeGreaterThanOrEqual(4)
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(false)
  })

  it('empty ⇒ 官方 Empty 空态(默认槽)', () => {
    const w = mountInHost(StackTable, { props: { empty: true } })
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(true)
    expect(w.find('[data-slot="stack-table-loading"]').exists()).toBe(false)
  })

  it('空态槽可自定义覆写(宿主词条单源)', () => {
    const w = mountInHost(StackTable, {
      props: { empty: true },
      slots: { empty: () => 'CUSTOM-EMPTY' },
    })
    expect(w.text()).toContain('CUSTOM-EMPTY')
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(false)
  })

  it('未声明两态 ⇒ 原表体零增节点(既有宿主零回归)', () => {
    const w = mountInHost(StackTable)
    expect(w.find('[data-slot="stack-table-loading"]').exists()).toBe(false)
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(false)
  })
})
