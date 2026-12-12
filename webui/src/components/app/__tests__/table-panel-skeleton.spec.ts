import { mountInHost } from '@/tests/host'
import { describe, expect, it } from 'vitest'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'

/**
 * 2026-12-12 业主令①⑨:列表骨架只有一套几何。
 * 判据:容器 gap 可显式 0/3/4;行体 divide-y 无 gap;单行 36px(h-9);
 * 表头 40px(h-10);分页 mt-4。
 */
describe('TablePanelSkeleton 统一列表几何', () => {
  it('bare 吃显式 gap,行体 divide-y,行高/表头/分页与真实表格同尺', () => {
    const w = mountInHost(TablePanelSkeleton, {
      props: { bare: true, gap: 4, rows: 3, toolbar: false, pager: true },
    })
    const root = w.find('[data-testid="table-panel-skeleton"]')
    expect(root.classes()).toContain('gap-4')
    expect(root.classes()).not.toContain('gap-2')
    expect(w.findAll('.divide-y > *').length).toBe(3)
    for (const row of w.findAll('.divide-y > *')) {
      expect(row.classes()).toContain('h-9')
      expect(row.classes()).toContain('rounded-none')
    }
    expect(w.find('.h-10').exists()).toBe(true)
    expect(w.find('.mt-4.h-8').exists()).toBe(true)
  })

  it('gap=0 与双行档可表达真实面板节奏', () => {
    const w = mountInHost(TablePanelSkeleton, {
      props: { bare: true, gap: 0, rows: 2, rowHeight: 'two-line', toolbar: false, pager: false },
    })
    expect(w.find('[data-testid="table-panel-skeleton"]').classes()).toContain('gap-0')
    for (const row of w.findAll('.divide-y > *')) expect(row.classes()).toContain('h-12')
    expect(w.find('.mt-4.h-8').exists()).toBe(false)
  })
})
