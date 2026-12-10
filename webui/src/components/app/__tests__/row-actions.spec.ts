/** BROMINE_V1 D2（令③⑩；ADR-BR-02）：行操作唯一触发器。 */
import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import { SquarePen, Trash2 } from 'lucide'
import RowActions from '@/components/app/RowActions.vue'

describe('RowActions（BROMINE_V1 D2；令⑩）', () => {
  it('每行恰一枚「更多」触发器（不把动作平铺）', () => {
    const wrapper = mountInHost(RowActions, {
      props: { items: [
        { key: 'edit', label: '编辑', icon: SquarePen, onSelect: vi.fn() },
        { key: 'delete', label: '删除', icon: Trash2, destructive: true, onSelect: vi.fn() },
      ] },
    })
    const triggers = wrapper.findAll('button')
    expect(triggers).toHaveLength(1)
    expect(triggers[0]!.attributes('data-testid')).toBe('row-more')
    expect(triggers[0]!.attributes('aria-label')).toBe(t('common.moreActions'))
  })

  it('语义槽：动作声明为数据，页面不写第二份按钮簇', () => {
    const edit = vi.fn()
    const wrapper = mountInHost(RowActions, {
      props: { items: [{ key: 'edit', label: '编辑', icon: SquarePen, onSelect: edit }] },
    })
    expect(wrapper.html()).not.toContain('<a ')
    expect(wrapper.html()).not.toContain('router-link')
  })
})
