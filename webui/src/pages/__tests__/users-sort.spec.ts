import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import type { AdminUserRow } from '@/api'
import { usersApi } from '@/api'
import { t } from '@/locales'

/**
 * 业主令⑮:用户列表用户名/余额排序。
 * - 表头按钮循环 asc→desc→asc;切换列从 asc 起步;
 * - th aria-sort = ascending/descending/none;
 * - 请求参数带 sort/order,排序变化回到第 1 页。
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

function user(id: string, username: string): AdminUserRow {
  return {
    user: {
      id,
      username,
      email: null,
      is_admin: false,
      is_active: true,
      email_verified: true,
      is_initial_admin: false,
      is_tester: false,
      created_at: '2026-09-10T00:00:00Z',
      last_login_at: null,
      last_login_ip: '',
    },
    token_version: 0,
  }
}

const rows = [user('u-alice', 'alice'), user('u-bob', 'bob')]

async function mountPanel() {
  setActivePinia(createPinia())
  vi.mocked(usersApi.users).mockResolvedValue({ users: rows, total: 100, page: 1, page_size: 20 })
  const wrapper = mountInHost(await import('@/components/console/UsersPanel.vue').then(m => m.default), { attachTo: document.body })
  await vi.waitFor(() => expect(usersApi.users).toHaveBeenCalled())
  await vi.waitFor(() => expect(wrapper.findAll('table tbody tr').length).toBeGreaterThan(0))
  return wrapper
}

function lastCall() {
  return vi.mocked(usersApi.users).mock.calls.at(-1)!
}

function ariaSortOf(wrapper: ReturnType<typeof mountInHost>, column: 'username' | 'balance') {
  const heads = wrapper.findAll('table')[0]!.findAll('thead th')
  return heads[column === 'username' ? 1 : 3]!.attributes('aria-sort')
}

describe('UsersPage 用户名/余额排序 (业主令⑮)', () => {
  it('default-sort-is-username-asc: 初始请求与 aria-sort', async () => {
    const wrapper = await mountPanel()
    expect(lastCall()[6]).toBe('username')
    expect(lastCall()[7]).toBe('asc')
    expect(ariaSortOf(wrapper, 'username')).toBe('ascending')
    expect(ariaSortOf(wrapper, 'balance')).toBe('none')
    // 表头排序按钮携带图标
    expect(wrapper.find('[data-testid="users-sort-username"] svg').exists()).toBe(true)
    expect(wrapper.find('[data-testid="users-sort-balance"] svg').exists()).toBe(true)
    wrapper.unmount()
  })

  it('username-header-toggles-asc-desc: 请求参数与 aria-sort 同步', async () => {
    const wrapper = await mountPanel()
    const before = vi.mocked(usersApi.users).mock.calls.length

    await wrapper.find('[data-testid="users-sort-username"]').trigger('click')
    await vi.waitFor(() => expect(vi.mocked(usersApi.users).mock.calls.length).toBeGreaterThan(before))
    expect(lastCall()[6]).toBe('username')
    expect(lastCall()[7]).toBe('desc')
    expect(ariaSortOf(wrapper, 'username')).toBe('descending')

    await wrapper.find('[data-testid="users-sort-username"]').trigger('click')
    await vi.waitFor(() => expect(lastCall()[7]).toBe('asc'))
    expect(ariaSortOf(wrapper, 'username')).toBe('ascending')
    wrapper.unmount()
  })

  it('balance-header-switches-column-from-asc: 切换列 = 升序起步', async () => {
    const wrapper = await mountPanel()

    await wrapper.find('[data-testid="users-sort-balance"]').trigger('click')
    await vi.waitFor(() => expect(lastCall()[6]).toBe('balance'))
    expect(lastCall()[7]).toBe('asc')
    expect(ariaSortOf(wrapper, 'balance')).toBe('ascending')
    expect(ariaSortOf(wrapper, 'username')).toBe('none')

    await wrapper.find('[data-testid="users-sort-balance"]').trigger('click')
    await vi.waitFor(() => expect(lastCall()[7]).toBe('desc'))
    expect(ariaSortOf(wrapper, 'balance')).toBe('descending')
    wrapper.unmount()
  })

  it('sort-change-resets-to-page-one: 第 2 页排序 → 第 1 页', async () => {
    const wrapper = await mountPanel()
    const next = wrapper.find(`[aria-label="${t('common.nextPage')}"]`)
    expect(next.exists()).toBe(true)
    await next.trigger('click')
    await vi.waitFor(() => expect(lastCall()[0]).toBe(2))

    await wrapper.find('[data-testid="users-sort-username"]').trigger('click')
    await vi.waitFor(() => expect(lastCall()[6]).toBe('username'))
    expect(lastCall()[0]).toBe(1)
    expect(lastCall()[7]).toBe('desc')
    wrapper.unmount()
  })
})
