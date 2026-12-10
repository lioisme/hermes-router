/**
 * 设置页板块恒展开契约(2026-12-09 业主需求①)。
 *
 * 七分区内的二级板块不得再出现折叠控件;`ReservedUsernamesCard` 的“新建组”
 * 是表单披露,不在本判据面。
 */
import { describe, expect, it } from 'vitest'

const GROUP_SOURCE = Object.values(
  import.meta.glob<string>('../../components/console/SettingsGroup.vue', {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)[0] ?? ''

const SETTINGS_SOURCE = Object.values(
  import.meta.glob<string>('../../pages/console/ConsoleSettingsPage.vue', {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)[0] ?? ''

describe('系统设置板块零折叠', () => {
  it('SettingsGroup 不再使用 Collapsible', () => {
    expect(GROUP_SOURCE).toContain('<section')
    expect(GROUP_SOURCE).not.toContain('Collapsible')
    expect(GROUP_SOURCE).not.toContain('ChevronDown')
  })

  it('设置页仍使用二级板块容器(≥12 处)', () => {
    const count = (SETTINGS_SOURCE.match(/<SettingsGroup\b/g) ?? []).length
    expect(count, '二级板块数量骤降 = 扫描面或页面结构被改').toBeGreaterThanOrEqual(12)
  })
})
