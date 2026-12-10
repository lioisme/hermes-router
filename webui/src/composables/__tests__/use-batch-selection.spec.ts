import { describe, expect, it } from 'vitest'
import { nextTick, ref } from 'vue'
import { useBatchSelection } from '../useBatchSelection'

/**
 * 批量勾选不变量(MOSCOVIUM_V1 D8;WO-114 令⑧根修):
 * 「选择 ⊆ 可选集」在组合式内自动维持 —— 可选集任何变化(翻页/筛选/换作用域)
 * 自动清理失效选择,宿主页不再依赖逐点手调 syncVisible(B2 根因)。
 */
describe('useBatchSelection', () => {
  it('auto-prune: 可选集变化自动清理失效选择(隐藏行零提交)', async () => {
    const visible = ref(['a', 'b', 'c'])
    const batch = useBatchSelection(() => visible.value)
    batch.toggle('a')
    batch.toggle('b')
    expect(batch.count.value).toBe(2)
    // 换页/换作用域:可见集变化 ⇒ 选择自动收缩到新可选集
    visible.value = ['b', 'd']
    await nextTick()
    expect(batch.isSelected('a')).toBe(false)
    expect(batch.isSelected('b')).toBe(true)
    expect(batch.count.value).toBe(1)
  })

  it('selectable-ids: 不可选行(内置/自我)勾选与全选均不收录,变化同样自动清理', async () => {
    const visible = ref(['a', 'b', 'c'])
    const selectable = ref(['a', 'c']) // b = builtin
    const batch = useBatchSelection(() => visible.value, () => selectable.value)
    batch.toggle('b')
    expect(batch.count.value).toBe(0)
    batch.toggleAll()
    expect(batch.count.value).toBe(2)
    expect(batch.isSelected('b')).toBe(false)
    // b 变为可选(如权限变化)⇒ 全选重新收录
    selectable.value = ['a', 'b', 'c']
    await nextTick()
    batch.toggleAll()
    expect(batch.count.value).toBe(3)
  })

  it('someSelected 半选态:部分勾选 = true,全选/空 = false', () => {
    const batch = useBatchSelection(() => ['a', 'b'])
    expect(batch.someSelected.value).toBe(false)
    batch.toggle('a')
    expect(batch.someSelected.value).toBe(true)
    batch.toggle('b')
    expect(batch.someSelected.value).toBe(false)
  })

  it('toggleAll 只作用可选集;clear 与显式 syncVisible 幂等', async () => {
    const visible = ref(['a', 'b'])
    const batch = useBatchSelection(() => visible.value)
    batch.selected.value.add('ghost')
    batch.syncVisible()
    expect(batch.count.value).toBe(0)
    batch.toggleAll()
    expect(batch.count.value).toBe(2)
    batch.clear()
    expect(batch.count.value).toBe(0)
  })
})
