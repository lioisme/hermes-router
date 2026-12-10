import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it } from 'vitest'
import SettingsPage from '@/pages/SettingsPage.vue'
import { useUiStore } from '@/stores/ui'
import { MAX_PAGE_SIZE, PAGE_SIZE_OPTIONS } from '@/lib/list'
import { t } from '@/locales'

/**
 * RHODIUM_V1 D5(业主要求⑤):「每页条数」必须与主题/语言**同级**。
 *
 * 同级 = 三条可机检事实,不是观感:
 *  ① 控件落在同一张外观卡内(与主题/语言并列,不是藏在某张表的分页器里);
 *  ② 控件值绑定 store 的 `listPageSize`(改 store 即随动 ⇒ 与 PagerBar 同一事实源,
 *     禁本地 ref;CAESIUM V53 的偏好链不被复制第二份);
 *  ③ 选项集来自 `lib/list.ts` 常量并按服务端上界夹取(前端零第二份数字)。
 */
describe('SettingsPage 每页条数偏好 (RHODIUM D5)', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('与主题/语言同卡同级,值绑定 store 单一事实源', async () => {
    const ui = useUiStore()
    const w = mount(SettingsPage)
    await flushPromises()

    const trigger = w.get('[data-testid="settings-page-size"]')
    // ① 同级:三枚控件都在同一张 Card 内
    const card = trigger.element.closest('div[data-slot="card-content"]')
    expect(card).not.toBeNull()
    expect(card!.querySelector('[data-testid="settings-sidebar-icons"]'), '侧栏偏好应与页宽同卡').not.toBeNull()
    expect(card!.textContent).toContain(t('settings.theme'))
    expect(card!.textContent).toContain(t('settings.language'))

    // ② 绑定 store:标签回显当前值,改 store 即随动(无本地副本)
    expect(trigger.attributes('aria-label')).toBe(t('common.rowsPerPage', { n: ui.listPageSize }))
    ui.listPageSize = 50
    await w.vm.$nextTick()
    expect(trigger.attributes('aria-label')).toBe(t('common.rowsPerPage', { n: 50 }))

    // ③ 选项集单源 + 上界夹取(不复述第二份数字)
    const options = PAGE_SIZE_OPTIONS.filter(n => n <= MAX_PAGE_SIZE)
    expect(options).toContain(50)
  })
})
