import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import DatePicker from '@/components/app/DatePicker.vue'
import DateRangePicker from '@/components/app/DateRangePicker.vue'
import { formatDateOnly } from '@/lib/format'
import { t } from '@/locales'

/**
 * STACK_V1 DP-01(要求「同屏一套日期字形」)的行为侧门禁。
 *
 * 判据取 `formatDateOnly` 而非任务书原文的 `formatDate`,是**实测后的改判**:
 * `formatDate` 属时间戳轨(`new Date('2026-09-25')` = UTC 零点 → 本地日),
 * 在负偏移时区会把日历日显示成前一天;而选择器的值本就是日历日字符串 ⇒ 走它
 * 才是「零换算」的同源。Windows 下 Node 不吃 `TZ`,时区偏移无法在单测复现,
 * 因此第二条判据改钉**源码事实**:两件选择器都不得引用时间戳轨。
 */
/** 源码事实面 = `?raw` glob(与 kv-row/metrics 两 spec 同法;jsdom 环境里无 node:fs)。 */
const SOURCES = import.meta.glob<string>(['../DatePicker.vue', '../DateRangePicker.vue'], {
  eager: true,
  query: '?raw',
  import: 'default',
})

describe('日期选择器显示轨单源 (STACK_V1 DP-01)', () => {
  it('trigger-uses-civil-date-formatter: 触发钮文本 == formatDateOnly(值)', async () => {
    const wrapper = mount(DatePicker, { props: { modelValue: '2026-09-25' } })
    const text = wrapper.find('button').text()
    expect(text).toBe(formatDateOnly('2026-09-25'))
    expect(text).toBe('2026-09-25')
    wrapper.unmount()
  })

  it('empty-falls-back-to-placeholder: 未选时呈占位文案,不呈空串', () => {
    const wrapper = mount(DatePicker, { props: { modelValue: null } })
    expect(wrapper.find('button').text()).toBe(t('common.datePlaceholder'))
    wrapper.unmount()
  })

  it('never-routes-through-timestamp-formatter: 两件均不吃时间戳轨', () => {
    // 扫描器自证:glob 空命中会让「零违规」变假绿(本仓两轮在册教训)。
    expect(Object.keys(SOURCES).length).toBe(2)
    for (const [name, src] of Object.entries(SOURCES)) {
      expect(src, `${name} 必须引 formatDateOnly`).toContain('formatDateOnly(')
      // `\bformatDate\(` 同时排除 formatDateOnly(With 后无 '(')与 formatDateTime
      expect(/\bformatDate\(/.test(src), `${name} 不得引 formatDate(日历日会被时区换算)`).toBe(false)
    }
  })
})

/**
 * **YTTERBIUM_V1 D10(第六十八次业主令⑩,2026-10-14)**:清除动作**内移弹层**。
 *
 * 病灶(审计 YT-18):清除 ✕ 以 `absolute` 挂在**触发器容器**内,弹层打开时它留在
 * 面板外(移动端窄屏尤显:✕ 悬在输入框右缘,与弹出的日历分离)⇒ 交互割裂。
 * 判据分两半:① 弹层打开后清除/完成动作**在弹层内容里**(结果级);② 触发器容器内
 * **零**清除键(旧形态的根因面,防「两处都放」的假修)。
 */

/**
 * **PLUMBUM_V1 D6(第七十一次业主令⑥ / 审计 PB-31/PB-32)**:清除键**回到触发器
 * 容器内** —— 本条**翻转** YTTERBIUM_V1 D10 的判据(令源冲突按「最新令意优先」
 * 改判;留痕见审计册 §6 R-01)。
 *
 * 应然形态(令⑥「在日期选择器的按钮中,而不是在日期选择器中」):
 *  ① ✕ 在**触发器容器**(包裹层)内,与触发器同缘(absolute right-1);
 *  ② ✕ **不在**弹层内容里(弹层里只有「完成」这个收束动作);
 *  ③ ✕ 与触发器是**兄弟**节点 —— 禁 `<button>` 内嵌交互内容(P1·HTML 内容模型),
 *     故断言持钮父节点 = 触发器 `button`(而非 ✕ 被 trigger 包住);
 *  ④ 有值才渲染,且带 `aria-label`(独立可聚焦控件,不靠图形传达语义)。
 */
describe('日期选择器清除动作回到触发器容器 (PLUMBUM_V1 D6 / 令⑥)', () => {
  it('clear-lives-in-trigger-container: 触发区内 ✕ 在位,弹层内零清除键', async () => {
    const wrapper = mount(DatePicker, { props: { modelValue: '2026-09-25' } })
    try {
      const clear = wrapper.find('[data-testid="date-picker-clear"]')
      expect(clear.exists(), '触发器容器内必须有清除键(令⑥)').toBe(true)
      expect(clear.attributes('aria-label')).toBe(t('common.clear'))
      // ③ 兄弟关系:触发器 button 与 ✕ 同父(不是 ✕ 嵌在 button 里)
      const trigger = wrapper.find('button[role="combobox"]')
      expect(trigger.exists()).toBe(true)
      expect(clear.element.parentElement).toBe(trigger.element.parentElement)
      expect(trigger.element.contains(clear.element), '禁 <button> 内嵌交互内容').toBe(false)

      await trigger.trigger('click')
      await nextTick()
      const content = document.body.querySelector('[data-slot="popover-content"]')
      expect(content, '弹层未打开(判据空转)').not.toBeNull()
      expect(content!.querySelector('[data-testid="date-picker-done"]'), '完成键在弹层内').not.toBeNull()
      expect(
        content!.querySelector('[data-testid="date-picker-clear"]'),
        '弹层内不得再有清除键(两处都放 = 假修)',
      ).toBeNull()
    }
    finally {
      wrapper.unmount()
      document.body.innerHTML = ''
    }
  })

  it('range-clear-lives-in-trigger-container: 区间选择器同判据', async () => {
    const wrapper = mount(DateRangePicker, {
      props: { from: '2026-09-01', to: '2026-09-30' },
    })
    try {
      const clear = wrapper.find('[data-testid="date-range-clear"]')
      expect(clear.exists(), '触发器容器内必须有清除键(令⑥)').toBe(true)
      expect(clear.attributes('aria-label')).toBe(t('common.clear'))
      const trigger = wrapper.find('button')
      expect(trigger.exists()).toBe(true)
      expect(clear.element.parentElement).toBe(trigger.element.parentElement)

      await trigger.trigger('click')
      await nextTick()
      const content = document.body.querySelector('[data-slot="popover-content"]')
      expect(content, '弹层未打开(判据空转)').not.toBeNull()
      expect(content!.querySelector('[data-testid="date-range-done"]')).not.toBeNull()
      expect(content!.querySelector('[data-testid="date-range-clear"]')).toBeNull()
    }
    finally {
      wrapper.unmount()
      document.body.innerHTML = ''
    }
  })

  it('clear-absent-without-value: 未选值时不渲染清除键(不占位不误导)', () => {
    const wrapper = mount(DatePicker, { props: { modelValue: null } })
    expect(wrapper.find('[data-testid="date-picker-clear"]').exists()).toBe(false)
    wrapper.unmount()
  })
})
