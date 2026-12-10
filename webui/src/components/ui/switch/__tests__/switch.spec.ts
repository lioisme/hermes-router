import { describe, expect, it } from 'vitest'
import { defineComponent, h, ref, nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { Switch } from '@/components/ui/switch'

/** P0 取证:reka-ui Switch 对受控 model-value 的渲染契约(历史任务书 T0.1) */
describe('Switch rendering contract', () => {
  const Host = defineComponent({
    props: { initial: { type: Boolean, default: true } },
    setup(props) {
      const checked = ref(props.initial)
      return () =>
        h(Switch, {
          modelValue: checked.value,
          'onUpdate:modelValue': (v: boolean) => (checked.value = v),
        })
    },
  })

  it('renders checked state when model-value is true', async () => {
    const w = mount(Host, { props: { initial: true } })
    await nextTick()
    const root = w.find('[data-slot="switch"]')
    expect(root.attributes('data-state')).toBe('checked')
    expect(root.attributes('aria-checked')).toBe('true')
  })

  it('renders unchecked state when model-value is false', async () => {
    const w = mount(Host, { props: { initial: false } })
    await nextTick()
    expect(w.find('[data-slot="switch"]').attributes('data-state')).toBe('unchecked')
  })

  it('integer 1 silently renders unchecked (strict-equality contract)', async () => {
    // G-R4c 防御证据:reka-ui checked = modelValue === trueValue(布尔严格全等)
    const w = mount(Host, { props: { initial: 1 as unknown as boolean } })
    await nextTick()
    expect(w.find('[data-slot="switch"]').attributes('data-state')).toBe('unchecked')
  })
})
