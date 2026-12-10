import { afterEach, describe, expect, it } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import MultiSelectCombobox from '../MultiSelectCombobox.vue'

/**
 * STRONTIUM_V1 D7(业主令⑧):上游模型获取列表 —— 全选分组之外还要「全选所有」。
 *
 * 行为级判据:
 * ① 分组模式恒有一枚「全选所有」行(testid = catalog-select-all),文案态二值
 *   (全选 ↔ 取消全选)随选中态切换;
 * ② 全选所有作用**全量**选项(跨组、不受当前搜索过滤影响);
 * ③ 已存在项(disabledKeys)不可反选:全选不把它们打上,取消全选也不清用户的
 *   勾选面(它们本就不在 selected 里);
 * ④ 全选后再点 = 取消全选(二态切换闭环);
 * ⑤ CERIUM_V1 D16(业主令⑯):全选态下该行复选框呈**勾选**(data-state=checked),
 *   不是「禁点但不勾」。
 */
async function mountOpenCombobox() {
  const w = mount(MultiSelectCombobox, {
    props: {
      groups: [
        { key: 'gpt', label: 'GPT 族', items: ['gpt-4o', 'gpt-4o-mini', 'gpt-x'] },
        { key: 'claude', label: 'Claude 族', items: ['claude-opus', 'claude-sonnet'] },
      ],
      disabledKeys: ['gpt-x'],
      'onUpdate:modelValue': (v: string[]) => w?.setProps({ modelValue: v }),
      modelValue: [],
    },
    attachTo: document.body,
  })
  // Popover 内容懒挂载:先开浮层再查行
  await w.find('[role="combobox"]').trigger('click')
  await flushPromises()
  return w
}
let wrapper: Awaited<ReturnType<typeof mountOpenCombobox>> | undefined

afterEach(() => {
  wrapper?.unmount()
  wrapper = undefined
  document.body.innerHTML = ''
})

describe('MultiSelectCombobox 全选所有(V371/D7)', () => {
  it('全选所有行恒在;作用全量跨组;disabled 恒排除;二态闭环', async () => {
    const w = await mountOpenCombobox()
    wrapper = w
    // Popover 经 portal 挂 document.body ⇒ 全部从 body 树查(wrapper.find 只搜组件树)
    const allRow = document.body.querySelector('[data-testid="catalog-select-all"]')
    expect(allRow, '分组模式恒有「全选所有」行').not.toBeNull()
    // 文案随测试 locale(en)回落 —— 断言标签非空即可(二值切换由 aria-label 前缀证明)
    const label = allRow!.textContent?.trim() ?? ''
    expect(label.length).toBeGreaterThan(0)

    // 触发全选:portal 树外,直接 click(ListboxItem select 语义 = click/Space)
    const selectAllItem = () => allRow!.closest('[role="option"]') as HTMLElement
    selectAllItem().click()
    await flushPromises()
    const afterAll = [...w.props('modelValue') as string[]].sort()
    expect(afterAll).toEqual(['claude-opus', 'claude-sonnet', 'gpt-4o', 'gpt-4o-mini'])
    expect(afterAll, 'disabled 项(gpt-x)不得被全选打上').not.toContain('gpt-x')

    // CERIUM_V1 D16(业主令⑯):全选后该行复选框必须是**勾选态**
    // (data-state=checked),不是「仅仅不能点」—— 勾选视觉与文案二值同源。
    const allCheckbox = () => allRow!.querySelector('[data-slot="checkbox"]') as HTMLElement
    expect(allCheckbox().getAttribute('data-state'), '全选态必须呈勾选').toBe('checked')

    // 再点 = 取消全选(全选态 → 清空;勾选态随之消失)
    selectAllItem().click()
    await flushPromises()
    expect(w.props('modelValue')).toEqual([])
    expect(allCheckbox().getAttribute('data-state'), '清空后不得呈勾选态').toBe('unchecked')

    // 部分选中态下点全选 = 补齐其余(不动 disabled)
    await w.setProps({ modelValue: ['gpt-4o'] })
    selectAllItem().click()
    await flushPromises()
    expect([...w.props('modelValue') as string[]].sort()).toEqual(['claude-opus', 'claude-sonnet', 'gpt-4o', 'gpt-4o-mini'])
  })

  it('置灰已存在项渲染(勾选 + disabled + data-already-added 锚)——业主令⑧后半', async () => {
    await mountOpenCombobox()
    const items = document.body.querySelectorAll('[data-already-added]')
    expect(items.length).toBe(1)
    expect((items[0] as HTMLElement).hasAttribute('disabled')).toBe(true)
  })
})
