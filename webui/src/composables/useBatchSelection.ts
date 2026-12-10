import { computed, ref, watch } from 'vue'

/**
 * 批量勾选状态(PORTAL_V2 §5.4:提供商/上游模型/平台模型/用户四页共用)。
 * 以当前页可见 id 集合为准;切换数据后调用 `syncVisible` 清理失效选择。
 *
 * ZENITH_V1 D10:`selectableIds` 可选 —— 传入「允许被框选的 id 子集」,
 * 勾选/全选/全选态计算全部以可选集为准(用户页 = 排除自我与初始管理员;
 * 未传 = 旧行为,全部可见 id 可选)。
 *
 * NEXUS_V2 D7(REQ-07 P0 根因):`selected` 恒为**同一 Set 引用**上的原位
 * add/delete —— 禁整体替换(整 Set 换引用)。ref 深层
 * reactive 化后 `has(id)` 按**键级**追踪依赖,配合行级 v-memo,勾一行 =
 * 恰一行更新;整体替换会换 Set 引用,令所有读到 `.value` 的渲染效应整体
 * 失效(列表多/勾选多时逐帧全表重渲染的放大器)。
 */
export function useBatchSelection(
  visibleIds: () => (number | string)[],
  selectableIds?: () => (number | string)[],
) {
  const selected = ref<Set<number | string>>(new Set())

  const selectable = computed(() => (selectableIds ? selectableIds() : visibleIds()))

  /** 命中判定 O(1)(旧 `includes` 线性扫在页大时进入渲染热路径) */
  const selectableSet = computed(() => new Set(selectable.value))

  const count = computed(() => selected.value.size)

  const allSelected = computed(() => {
    const ids = selectableSet.value
    if (ids.size === 0) return false
    // 直接迭代(RHODIUM D8:旧 `[...ids].every()` 每次重算都拷一个数组)
    for (const id of ids) {
      if (!selected.value.has(id)) return false
    }
    return true
  })

  const someSelected = computed(() => {
    if (allSelected.value) return false
    for (const id of selectableSet.value) {
      if (selected.value.has(id)) return true
    }
    return false
  })

  const isSelected = (id: number | string): boolean => selected.value.has(id)

  function toggle(id: number | string): void {
    if (!selectableSet.value.has(id)) return
    if (selected.value.has(id)) selected.value.delete(id)
    else selected.value.add(id)
  }

  function toggleAll(): void {
    if (allSelected.value) selected.value.clear()
    else for (const id of selectableSet.value) selected.value.add(id)
  }

  /** 数据刷新后清理已不可见/不可选的选择 */
  function syncVisible(): void {
    const visible = selectableSet.value
    for (const id of [...selected.value]) {
      if (!visible.has(id)) selected.value.delete(id)
    }
  }

  // MOSCOVIUM_V1 D8(WO-114 令⑧根修):「选择 ⊆ 可选集」升级为**组合式不变量**
  // —— 可选集任何变化(翻页/筛选/换作用域/行级更新)自动清理失效选择,
  // 七个宿主页不再依赖逐点手调 `syncVisible`(旧形态 4/7 页漏调 ⇒ 隐藏行/
  // 跨实例提交,批量删除误伤的根因)。显式 `syncVisible` 保留 = 兼容旧调用点,
  // 幂等无副作用。
  watch(selectableSet, () => syncVisible())

  function clear(): void {
    selected.value.clear()
  }

  return { selected, isSelected, count, allSelected, someSelected, toggle, toggleAll, syncVisible, clear }
}
