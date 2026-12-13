import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import type { AdminUserRow } from '@/api'
import { usersApi } from '@/api'
import { t } from '@/locales'
import { firstOrderViolation } from '@/lib/domain/metrics'

/**
 * ORBIT_V1 P10 契约(§6.4):
 * - Switch 仅对「自己 + 初始管理员」禁用(删除 is_admin blanket);
 * - 初始管理员行显示徽标且删除项不渲染;普通用户行删除项可见。
 * AURUM_V1:
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return { ...original, usersApi: { ...original.usersApi, users: vi.fn() } }
})

vi.mock('@/stores/session', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/stores/session')>()
  const store = original.useSessionStore
  return {
    ...original,
    useSessionStore: () => {
      const s = store()
      return { ...s, me: { user: { id: 'u-root', username: 'root', is_admin: true, is_initial_admin: true } } }
    },
  }
})

// APEX_V1 D2:行导航断言经 mock 前缀变量捕获 router.push(vi.mock 工厂合法引用)
const mockPushes: string[] = []

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: (...a: string[]) => { mockPushes.push(...a) } }),
  useRoute: () => ({ params: {} }),
}))

function user(id: string, username: string, opts: { admin?: boolean, initial?: boolean, active?: boolean } = {}): AdminUserRow {
  return {
    user: {
      id,
      username,
      email: null,
      is_admin: opts.admin ?? false,
      is_active: opts.active ?? true,
      email_verified: true,
      is_initial_admin: opts.initial ?? false,
      is_tester: false,
      created_at: '2026-09-10T00:00:00Z',
      last_login_at: null,
      last_login_ip: '',
    },
    token_version: 0,
  }
}

async function mountWith(rows: AdminUserRow[]) {
  setActivePinia(createPinia())
  vi.mocked(usersApi.users).mockResolvedValue({ users: rows, total: rows.length, page: 1, page_size: 20 })
  const wrapper = mountInHost(await import('@/components/console/UsersPanel.vue').then(m => m.default), { attachTo: document.body })
  await vi.waitFor(() => expect(wrapper.findAll('table tbody tr').length).toBeGreaterThan(0))
  return wrapper
}

function switchOf(wrapper: ReturnType<typeof mountInHost>, index: number) {
  return wrapper.findAll('table tbody button[role="switch"]')[index]!
}

describe('UsersPage 开关与删除 (ORBIT_V1)', () => {
  it('users-switch-enabled-for-non-self-non-initial', async () => {
    // 初始管理员(自己)行禁用;普通管理员与普通用户行可用
    const rows = [
      user('u-root', 'root', { admin: true, initial: true }),
      user('u-admin2', 'admin2', { admin: true }),
      user('u-alice', 'alice'),
    ]
    const wrapper = await mountWith(rows)
    expect(switchOf(wrapper, 0).attributes('disabled')).toBeDefined()
    expect(switchOf(wrapper, 1).attributes('disabled')).toBeUndefined()
    expect(switchOf(wrapper, 2).attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })

  it('users-delete-hidden-for-self-and-initial', async () => {
    const rows = [
      user('u-root', 'root', { admin: true, initial: true }),
      user('u-alice', 'alice'),
    ]
    const wrapper = await mountWith(rows)
    expect(wrapper.html()).toContain(t('users.initialAdmin'))
    // 初始管理员行(自己)菜单不含删除项;普通用户行含
    const triggers = wrapper.findAll('[aria-label="' + t('common.moreActions') + '"]')
    await triggers[0]!.trigger('click')
    await new Promise(r => setTimeout(r, 50))
    expect(document.body.textContent).not.toContain(t('users.deleteAction'))
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await new Promise(r => setTimeout(r, 50))
    await triggers[1]!.trigger('click')
    await new Promise(r => setTimeout(r, 50))
    expect(document.body.textContent).toContain(t('users.deleteAction'))
    wrapper.unmount()
  })
})

describe('UsersPage 行导航与去 ID (APEX_V1 D1/D2)', () => {
  it('row-name-cell-hides-uuid: 列表不再渲染唯一 ID(副行仅注册时间)', async () => {
    const uuid = '0198f3a7-4c2e-7a31-9b1d-0f2e6d3a5b77'
    const wrapper = await mountWith([user(uuid, 'alice')])
    expect(wrapper.html()).not.toContain(uuid.slice(0, 8))
    expect(wrapper.html()).toContain('alice')
    wrapper.unmount()
  })

  it('row-click-navigates-to-profile: 行单元格点击 → /user/:id', async () => {
    mockPushes.length = 0
    const rows = [user('u-bob', 'bob'), user('u-carol', 'carol')]
    const wrapper = await mountWith(rows)
    const tr = wrapper.findAll('table tbody tr')[1]!
    // td[1] = 名称列(纯展示区,非交互控件)
    await tr.findAll('td')[1]!.trigger('click')
    expect(mockPushes).toContain('/id/carol')
    wrapper.unmount()
  })

  it('switch-click-does-not-navigate: 行内开关点击不冒泡为导航(APEX D2 交互守卫)', async () => {
    mockPushes.length = 0
    const rows = [user('u-alice', 'alice'), user('u-bob', 'bob')]
    const wrapper = await mountWith(rows)
    await switchOf(wrapper, 1)!.trigger('click')
    expect(mockPushes).toHaveLength(0)
    wrapper.unmount()
  })
})

/**
 * OBSIDIAN_V1 D1(业主要求③⑤⑬):用户表 = 实体表,列序必须是
 * TABLE_ORDERS.entity 的子序列(check → identity → attribute → status → time → action),
 * 且指标列标签走 metrics.* 单源;断点砍列(hidden xl:table-cell)形态禁回潮。
 */
describe('UsersPage 列序契约 (OBSIDIAN_V1 D1)', () => {
  it('column-order-is-entity-archetype: 最近登录列在状态之前、状态紧邻操作列(BROMINE_V1 D2)', async () => {
    const wrapper = await mountWith([user('u-alice', 'alice')])
    const heads = wrapper.findAll('table')[0]!.findAll('thead th').map(h => h.text())
    expect(heads).toEqual([
      '', // COL.check(全选勾选框)
      t('users.columnUsername'), // identity(用户名 + 角色徽标 + 邮箱副行)
      t('users.columnTokenVersion'), // attribute(badge 档)
      t('wallet.balance'), // attribute(WO-120 令③:余额列,紧随版本标记)
      t('users.columnLastLogin'), // time(令③:状态列必须紧邻操作列)
      t('metrics.status'), // status(恒在 action 之前)
      '', // action(恒末)
    ])
    // 首列序违例判据由 lib/metrics 单源给出(此处的键序即页面实现序)
    // OBSIDIAN_V2 D1(要求①):邮箱与角色由独立列降为身份列首/副行 ⇒ 9 列 → 7 列
    // RUBIDIUM_V1 D5(V364):测试人员开关撤出列表(收编行操作菜单勾选项)⇒ 8 列 → 7 列
    // FERRUM_V1 D5/FR-24:订阅域物理退役,订阅列删除 ⇒ 7 列 → 6 列
    const keys = ['check', 'identity', 'attribute', 'attribute', 'time', 'status', 'action'] as const
    expect(firstOrderViolation('entity', keys)).toBeNull()
    // C-F:窄屏收缩而非砍列 ⇒ 全站唯一的断点砍列形态禁回潮
    expect(wrapper.html()).not.toContain('xl:table-cell')
    wrapper.unmount()
  })
})
