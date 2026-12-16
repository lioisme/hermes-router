import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import FilterSelect from '../FilterSelect.vue'

/**
 * FILTER_UNIFORMITY:全站数据筛选器唯一实现。
 * 判据 = 选择回写、搜索过滤、禁用不开浮层、testid 透传(触发器/搜索框/选项)。
 */
const OPTIONS = [
  { value: 'all', label: 'All providers' },
  { value: 'alpha', label: 'Alpha Cloud' },
  { value: 'beta', label: 'Beta Cloud' },
]

let wrapper: ReturnType<typeof mount> | undefined

function mountSelect(props: Record<string, unknown> = {}) {
  wrapper = mount(FilterSelect, {
    props: {
      modelValue: 'all',
      options: OPTIONS,
      label: 'Provider filter',
      placeholder: 'All providers',
      emptyText: 'No results',
      testid: 'provider-filter',
      ...props,
    },
    attachTo: document.body,
  })
  return wrapper
}

async function open() {
  await wrapper!.get('[role="combobox"]').trigger('click')
  await flushPromises()
}

afterEach(() => {
  wrapper?.unmount()
  wrapper = undefined
  document.body.innerHTML = ''
})

describe('FilterSelect', () => {
  it('select: 点选项回写选中值并回显标签', async () => {
    mountSelect()
    await open()
    const item = document.body.querySelector('[data-testid="provider-filter-option-beta"]')
    expect(item, '选项 testid 必须由 testid + value 派生').not.toBeNull()
    ;(item as HTMLElement).click()
    await flushPromises()
    expect(wrapper!.emitted('update:modelValue')).toEqual([['beta']])

    await wrapper!.setProps({ modelValue: 'beta' })
    expect(wrapper!.get('[data-testid="provider-filter"]').text()).toContain('Beta Cloud')
  })

  it('searchable-off-by-default: 缺省展开无搜索框(T1 白名单)', async () => {
    mountSelect()
    await open()
    expect(document.body.querySelector('[data-testid="provider-filter-search"]')).toBeNull()
  })

  it('search: 显式 searchable 后输入过滤选项,无命中出空态', async () => {
    mountSelect({ searchable: true })
    await open()
    const input = document.body.querySelector('[data-testid="provider-filter-search"]') as HTMLInputElement | null
    expect(input, '搜索框 testid 必须由 testid 派生').not.toBeNull()
    input!.value = 'beta'
    input!.dispatchEvent(new Event('input', { bubbles: true }))
    await flushPromises()
    expect(document.body.querySelector('[data-testid="provider-filter-option-beta"]')).not.toBeNull()
    expect(document.body.querySelector('[data-testid="provider-filter-option-alpha"]')).toBeNull()

    input!.value = 'zzz'
    input!.dispatchEvent(new Event('input', { bubbles: true }))
    await flushPromises()
    expect(document.body.textContent).toContain('No results')
  })

  it('options are not truncated and the trigger exposes the full label as title', async () => {
    mountSelect()
    await open()
    const item = document.body.querySelector('[data-testid="provider-filter-option-beta"]')
    const label = item?.querySelector('span.min-w-0')
    expect(label?.className).not.toContain('truncate')
    await wrapper!.setProps({ modelValue: 'beta' })
    expect(wrapper!.get('[data-testid="provider-filter"]').attributes('title')).toBe('Beta Cloud')
  })

  it('disabled: 触发钮禁用且不开浮层', async () => {
    mountSelect({ disabled: true })
    const trigger = wrapper!.get('[data-testid="provider-filter"]')
    expect((trigger.element as HTMLButtonElement).disabled).toBe(true)
    await trigger.trigger('click')
    await flushPromises()
    expect(document.body.querySelector('[data-testid="provider-filter-search"]')).toBeNull()
    expect(wrapper!.emitted('update:modelValue')).toBeUndefined()
  })

  it('testid: 未传时不渲染派生 id', async () => {
    mountSelect({ testid: undefined })
    expect(wrapper!.get('[role="combobox"]').attributes('data-testid')).toBeUndefined()
    await open()
    expect(document.body.querySelector('[data-testid^="provider-filter-option-"]')).toBeNull()
  })
})
