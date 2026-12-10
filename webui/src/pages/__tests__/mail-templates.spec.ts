import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import type { MailTemplateBinding, MailTemplateSetDto } from '@/api'
import { mailApi } from '@/api'
import { t } from '@/locales'

/**
 * RUTHENIUM_V1 D4 迁移:旧 mail-templates.spec 随页面重组改指邮件中心(MailCenterPage)。
 * GRANITE_V1 P15 契约(§6.4;取代 ORBIT_V1 单活 activate 契约):
 * - 素材库列表渲染(名称/覆盖槽位/绑定场景徽标);
 * - 三场景绑定 Select 渲染(当前绑定值来自 /admin/mail-template-bindings);
 * - 空态与删除回落警示。
 * ⚠ 场景绑定在「场景路由」Tab 内 ⇒ 挂载后须切 tab 才可见;此为 IA 归位的判据面。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    mailApi: {
      ...original.mailApi,
      mailTemplateSets: vi.fn(),
      mailTemplateBindings: vi.fn(),
      putMailTemplateBinding: vi.fn(),
    },
  }
})

vi.mock('@/stores/session', () => {
  const s = {
    isAuthed: true,
    isAdmin: true,
    me: { user: { id: 'u1', username: 'root', is_admin: true, is_initial_admin: true } },
    ensureReady: async () => undefined,
  }
  return { useSessionStore: () => s }
})

// BROMINE_V1 D8：邮件中心分区身份 = 同界面视图（`?view=` 镜像）
const routeState = vi.hoisted(() => ({ params: {} as Record<string, string>, query: {} as Record<string, string> }))
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
  useRoute: () => ({ params: routeState.params, query: routeState.query }),
}))

function set(id: number, name: string, bound_purposes: string[], slot_count = 0): MailTemplateSetDto {
  return {
    id, name, description: '', bound_purposes, slot_count,
    created_at: '2026-09-10T00:00:00Z', updated_at: '2026-09-10T00:00:00Z',
  }
}

function binding(purpose: MailTemplateBinding['purpose'], kind: 'builtin' | 'set', theme: string | null, set_id: number | null): MailTemplateBinding {
  return { purpose, kind, theme, set_id, set_name: set_id == null ? null : '品牌 A' }
}

async function mountWith(sets: MailTemplateSetDto[], bindings: MailTemplateBinding[] = [], tab: 'assets' | 'scenes' = 'assets') {
  routeState.params = {}
  routeState.query = { view: tab }
  setActivePinia(createPinia())
  vi.mocked(mailApi.mailTemplateSets).mockResolvedValue(sets)
  vi.mocked(mailApi.mailTemplateBindings).mockResolvedValue(bindings)
  const wrapper = mountInHost(await import('@/pages/console/MailCenterPage.vue').then(m => m.default))
  // D4:判据内容在 Tab 内 ⇒ 按 tab 取期望物(素材库 = 集合行;场景路由 = 三枚绑定 Select)
  const expected = tab === 'assets' ? (sets[0]?.name ?? t('mailTemplates.empty')) : t('mailHub.tabScenes')
  await vi.waitFor(() => expect(wrapper.html()).toContain(expected))
  return wrapper
}

describe('MailCenterPage 素材库与场景路由 (GRANITE → RUTHENIUM D4)', () => {
  it('mail-template-list-renders-coverage-and-bindings', async () => {
    const wrapper = await mountWith(
      [set(1, '品牌 A', ['register'], 3), set(2, '品牌 B', [], 0)],
      [binding('register', 'set', null, 1)],
    )
    expect(wrapper.html()).toContain('3 / 6')
    expect(wrapper.html()).toContain('0 / 6')
    expect(wrapper.html()).toContain(t('mailTemplates.purpose.register'))
    expect(wrapper.html()).toContain(t('mailTemplates.unbound'))
  })

  it('mail-template-scenario-binding-selects-render', async () => {
    // D4:场景绑定在「场景路由」Tab 内;三场景各一枚绑定 Select
    const wrapper = await mountWith(
      [set(1, '品牌 A', [], 0)],
      [binding('password_reset', 'builtin', 'bold', null)],
      'scenes',
    )
    const triggers = wrapper.findAll('[role="combobox"]')
    expect(triggers.length).toBe(3)
    expect(vi.mocked(mailApi.mailTemplateBindings)).toHaveBeenCalled()
  })

  it('mail-template-empty-state', async () => {
    const wrapper = await mountWith([], [])
    expect(wrapper.html()).toContain(t('mailTemplates.empty'))
  })
})
