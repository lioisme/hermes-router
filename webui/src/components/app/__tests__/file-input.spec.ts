import { mount } from '@vue/test-utils'
import { defineComponent, ref } from 'vue'
import { describe, expect, it, vi } from 'vitest'
import { Input } from '@/components/ui/input'

const Host = defineComponent({
  components: { UiInput: Input },
  setup() { return { value: ref<string | number>('hello') } },
  template: '<UiInput v-model="value" />',
})

describe('Input平台文件语义', () => {
  it('文件input事件不回写文件名且外部modelValue也不写入文件槽', async () => {
    const wrapper = mount(Input, { props: { modelValue: 'not-a-file' }, attrs: { type: 'file' } })
    const input = wrapper.get('input')
    const element = input.element as HTMLInputElement
    expect(element.value).toBe('')
    const assigned: unknown[] = []
    Object.defineProperty(element, 'value', {
      get: () => 'C:\\fakepath\\sample.png',
      set: (value: unknown) => { assigned.push(value); throw new DOMException('filename write forbidden', 'InvalidStateError') },
      configurable: true,
    })
    await input.trigger('input')
    await wrapper.setProps({ modelValue: 'another-file' })
    expect(assigned).toEqual([])
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
    wrapper.unmount()
  })

  it('文本保持双向模型和父值回填', async () => {
    const wrapper = mount(Host)
    await wrapper.get('input').setValue('updated')
    expect(wrapper.vm.value).toBe('updated')
    wrapper.vm.value = 'parent'
    await wrapper.vm.$nextTick()
    expect((wrapper.get('input').element as HTMLInputElement).value).toBe('parent')
    wrapper.unmount()
  })

  it('IME预编辑不更新模型或被父回填覆盖，结束只提交完整文本一次', async () => {
    const update = vi.fn()
    const wrapper = mount(Input, { props: { modelValue: 'before', 'onUpdate:modelValue': update } })
    const input = wrapper.get('input')
    await input.trigger('compositionstart')
    ;(input.element as HTMLInputElement).value = 'ni'
    await input.trigger('input')
    expect(update).not.toHaveBeenCalled()
    await wrapper.setProps({ modelValue: 'parent' })
    expect((input.element as HTMLInputElement).value).toBe('ni')
    ;(input.element as HTMLInputElement).value = '你'
    await input.trigger('compositionend')
    expect(update).toHaveBeenCalledExactlyOnceWith('你')
    wrapper.unmount()
  })

  it('number保持数值输入与空串语义', async () => {
    const update = vi.fn()
    const wrapper = mount(Input, { attrs: { type: 'number' }, props: { 'onUpdate:modelValue': update } })
    const input = wrapper.get('input')
    await input.setValue('2.5')
    expect(update).toHaveBeenLastCalledWith(2.5)
    await input.setValue('')
    expect(update).toHaveBeenLastCalledWith('')
    wrapper.unmount()
  })
})
