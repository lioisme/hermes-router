import { mountInHost } from '@/tests/host'
import { describe, expect, it } from 'vitest'
import StackTable from '@/components/app/StackTable.vue'

/**
 * URANIUM_V1 D10(令⑪):StackTable 统一空态槽。
 * 2026-12-12:首载骨架统一由 `TablePanelSkeleton` 承担，StackTable 不再持有
 * 第二套 loading 骨架。
 */
describe('StackTable 统一空态槽 (URANIUM D10 令⑪)', () => {
  it('empty ⇒ 官方 Empty 空态(默认槽)', () => {
    const w = mountInHost(StackTable, { props: { empty: true } })
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(true)
  })

  it('空态槽可自定义覆写(宿主词条单源)', () => {
    const w = mountInHost(StackTable, {
      props: { empty: true },
      slots: { empty: () => 'CUSTOM-EMPTY' },
    })
    expect(w.text()).toContain('CUSTOM-EMPTY')
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(false)
  })

  it('未声明空态 ⇒ 原表体零增节点(既有宿主零回归)', () => {
    const w = mountInHost(StackTable)
    expect(w.find('[data-slot="stack-table-empty"]').exists()).toBe(false)
  })
})
