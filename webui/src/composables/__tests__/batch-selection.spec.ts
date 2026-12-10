import { describe, expect, it } from 'vitest'
import { computed, defineComponent, h, nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { useBatchSelection } from '@/composables/useBatchSelection'

/**
 * NEXUS_V2 D7(REQ-07)表格性能契约:
 * - `selected` 恒同一 Set 引用原位 add/delete(禁整体替换)—— ref 深层
 *   reactive 化后 `has(id)` 按键级追踪;配合行级组件/v-memo,勾一行 =
 *   恰一行重渲染(旧整体替换实现换 Set 引用 → 100 行勾一个全表重渲染);
 * - `isSelected` 细粒度导出;`selectable` 命中判定 O(1);
 * - toggleAll/syncVisible/clear 全部原位变更,零 Set 重建。
 */

describe('useBatchSelection (NEXUS_V2 D7 in-place mutation contract)', () => {
  it('toggle-keeps-set-identity: 勾选前后 selected.value 为同一 Set 引用', () => {
    const ids = Array.from({ length: 100 }, (_, i) => i)
    const b = useBatchSelection(() => ids)
    const before = b.selected.value
    b.toggle(5)
    b.toggle(7)
    expect(b.selected.value).toBe(before)
    expect(b.isSelected(5)).toBe(true)
    expect(b.isSelected(7)).toBe(true)
    expect(b.count.value).toBe(2)
    b.toggle(5)
    expect(b.isSelected(5)).toBe(false)
  })

  it('toggle-guarded-by-selectable: 不可选 id 静默忽略;全选覆盖恰为可选集', () => {
    const b = useBatchSelection(() => [1, 2, 3], () => [2])
    b.toggle(1)
    expect(b.isSelected(1)).toBe(false)
    b.toggle(2)
    expect(b.isSelected(2)).toBe(true)
    // 可选集 {2} 已全选 → toggleAll = 反选(清空);再 toggleAll = 覆盖可选集
    b.toggleAll()
    expect(b.isSelected(2)).toBe(false)
    b.toggleAll()
    // 全选覆盖恰为可选集 {2}(可见 1/3 不入集)
    expect(b.isSelected(2)).toBe(true)
    expect(b.isSelected(1)).toBe(false)
    expect(b.isSelected(3)).toBe(false)
  })

  it('toggle-all-and-sync-in-place: 全选/清失效/清空均原位变更', () => {
    const b = useBatchSelection(() => [1, 2, 3])
    const before = b.selected.value
    b.toggleAll()
    expect(b.selected.value).toBe(before)
    expect(b.allSelected.value).toBe(true)
    b.toggleAll()
    expect(b.selected.value.size).toBe(0)
    b.toggleAll()
    b.syncVisible()
    expect(b.selected.value).toBe(before)
    b.clear()
    expect(b.selected.value.size).toBe(0)
    expect(b.someSelected.value).toBe(false)
  })
})

// ---- 100 行渲染放大断言:每行独立组件、自身读取 isSelected(键级依赖);
//      渲染计数 = 渲染函数实际执行次数(挂载 1 次 + 每次真实更新 +1) ----

const ids100 = Array.from({ length: 100 }, (_, i) => i + 1)
const batch = useBatchSelection(() => ids100)
const renderCounts = new Map<number, number>()

const PerfRow = defineComponent({
  name: 'PerfRow',
  props: { id: { type: Number, required: true } },
  setup(props) {
    return () => {
      renderCounts.set(props.id, (renderCounts.get(props.id) ?? 0) + 1)
      const checked = batch.isSelected(props.id)
      return h('div', { 'data-testid': `row-${props.id}` }, checked ? '1' : '0')
    }
  },
})

const Host = defineComponent({
  setup() {
    const rows = computed(() => ids100)
    return () => h('div', rows.value.map(id => h(PerfRow, { key: id, id })))
  },
})

describe('batch-selection render amplification (100 rows)', () => {
  it('toggle-one-renders-exactly-one-row', async () => {
    const wrapper = mount(Host)
    // 挂载:每行恰渲染 1 次
    expect([...renderCounts.values()].filter(n => n === 1)).toHaveLength(100)

    renderCounts.clear()
    batch.toggle(42)
    await nextTick()
    // 勾一行 = 恰 1 行重渲染;其余 99 行零渲染(旧实现 = 100 行全表重渲染)
    expect([...renderCounts.entries()]).toEqual([[42, 1]])

    renderCounts.clear()
    batch.toggle(77)
    await nextTick()
    expect([...renderCounts.entries()]).toEqual([[77, 1]])

    wrapper.unmount()
  })
})
