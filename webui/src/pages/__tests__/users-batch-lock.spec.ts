import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import type { AdminUserRow } from '@/api'
import { usersApi } from '@/api'

/**
 * ORION_V1 D12 契约(管理员行禁用复选框):
 * - 锁定行(自我 ‖ 初始管理员)勾选框**渲染但置灰禁用**(不渲染形态退役);
 * - 非锁定行勾选框可用;全选语义仍只圈可选集(可选集由 useBatchSelection 守)。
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

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn() }),
  useRoute: () => ({ params: {} }),
}))

function user(id: string, username: string, opts: { admin?: boolean, initial?: boolean } = {}): AdminUserRow {
  return {
    user: {
      id,
      username,
      email: null,
      is_admin: opts.admin ?? false,
      is_active: true,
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

describe('UsersPage 管理员行禁用勾选框 (ORION_V1 D12)', () => {
  it('locked-row-checkbox-disabled: 锁定行置灰可选集外,普通行可用', async () => {
    const rows = [
      user('u-root', 'root', { admin: true, initial: true }),
      user('u-alice', 'alice'),
    ]
    setActivePinia(createPinia())
    vi.mocked(usersApi.users).mockResolvedValue({ users: rows, total: rows.length, page: 1, page_size: 20 })
    const UsersPage = await import('@/components/console/UsersPanel.vue').then(mo => mo.default)
    const wrapper = mountInHost(UsersPage, { attachTo: document.body })
    await vi.waitFor(() => expect(wrapper.html()).toContain('alice'))
    // 每行一个勾选框;锁定行 disabled,普通行可用
    const checkboxes = wrapper.findAll('table tbody input[type="checkbox"], table tbody button[role="checkbox"]')
    expect(checkboxes.length).toBe(2)
    const locked = checkboxes[0]!
    const normal = checkboxes[1]!
    // reka Checkbox:disabled 态渲染 data-disabled / aria-disabled
    const isDisabled = (el: { attributes: (name: string) => string | undefined }) =>
      el.attributes('data-disabled') !== undefined || el.attributes('aria-disabled') === 'true' || el.attributes('disabled') !== undefined
    expect(isDisabled(locked)).toBe(true)
    expect(isDisabled(normal)).toBe(false)
    wrapper.unmount()
  })
})
