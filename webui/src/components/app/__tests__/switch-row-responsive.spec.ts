import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import SettingsSwitchRow from '../SettingsSwitchRow.vue'

/**
 * CERIUM_V1 D3(业主令③「身份与安全板块,板块名和其他组件是横向排列的,
 * 导致在移动端等场景文本严重错位」):开关行的响应式几何判据 ——
 *  · 根 Field 必须携带窄档纵排(`flex-col`)+ `sm` 起横排(`sm:flex-row`)的
 *    官方 form-row 同律断点(视口断点,与 DESIGN.md:319 `form-row` 同律:
 *    SWITCH_GROUP 裸行组无 @container 祖先,named container 查询恒假);
 *  · `sm` 起对齐 `items-center`(横排时开关与文本行垂直居中 = 官方 horizontal 档形态);
 *  · 无障碍契约零回退:label/for 配对与 aria-label 同源(V83 一键一槽位)。
 */
describe('SettingsSwitchRow 响应式几何(CERIUM D3)', () => {
  it('窄档纵排 + sm 横排的断点在根 Field 上(form-row 同律)', () => {
    const wrapper = mount(SettingsSwitchRow, {
      props: { label: '登录方式', checked: false },
    })
    const cls = wrapper.find('[data-slot="field"]').classes()
    expect(cls, '窄档必须纵排(板块名与开关不得同行)').toContain('flex-col')
    expect(cls, 'sm 起恢复官方横排').toContain('sm:flex-row')
    expect(cls, '横排档垂直居中(官方 horizontal 形态)').toContain('sm:items-center')
  })

  it('label/for 与 aria-label 同源(键盘可达零回退)', async () => {
    const wrapper = mount(SettingsSwitchRow, {
      props: { label: '邀请机制', checked: true, forId: 'invite-gate' },
    })
    const label = wrapper.find('label')
    expect(label.attributes('for')).toBe('invite-gate')
    // reka SwitchRoot = button[role=switch];checked 态走 data-state(无 checked 属性)
    const sw = wrapper.find('button[data-slot="switch"]')
    expect(sw.attributes('aria-label')).toBe('邀请机制')
    expect(sw.attributes('data-state')).toBe('checked')
  })
})
