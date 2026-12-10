/**
 * BERKELIUM_V1 D12(覆盖率棘轮):管理两页挂载面(支付治理 / 用户面板)。
 * 挂载即执行 setup + 首屏渲染;交互只点页面级直按钮(菜单/Portal 交互留 e2e)。
 */
import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'

const uiMock = vi.hoisted(() => ({ listPageSize: 20 }))
const sessionMock = vi.hoisted(() => ({
  user: { id: 'admin-1', username: 'admin', is_admin: true },
  token: null,
  logout: vi.fn(),
}))

const apiMock = vi.hoisted(() => ({
  paymentAdminApi: {
    drivers: vi.fn(),
    listProviders: vi.fn(),
    listOrders: vi.fn(),
    listAttempts: vi.fn(),
    listWithdrawals: vi.fn(),
    createProvider: vi.fn(),
    updateProvider: vi.fn(),
    deleteProvider: vi.fn(),
    probeProvider: vi.fn(),
    revealProvider: vi.fn(),
    reconcile: vi.fn(),
    cancel: vi.fn(),
    settleManual: vi.fn(),
    payWithdrawal: vi.fn(),
    rejectWithdrawal: vi.fn(),
  },
  usersApi: {
    users: vi.fn(),
    userWallet: vi.fn(),
    updateUser: vi.fn(),
    setUserStatus: vi.fn(),
    deleteUser: vi.fn(),
    revokeSessions: vi.fn(),
    resetPassword: vi.fn(),
    adjustWallet: vi.fn(),
    createUser: vi.fn(),
  },
  batchApi: { batch: vi.fn() },
  fieldErrors: vi.fn(() => ({})),
}))

vi.mock('@/api', () => apiMock)
vi.mock('@/oauth/api', () => ({ oauthApi: { start: vi.fn() }, oauthAdminApi: {} }))
vi.mock('@/oauth/pending', () => ({ setPendingProvider: vi.fn(), getPendingProvider: vi.fn(), clearPendingProvider: vi.fn() }))
vi.mock('@/oauth/composables/useOAuthIdentities', () => ({ useOAuthIdentities: () => ({ identities: [], loading: false, unlink: vi.fn(), refresh: vi.fn() }) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: {}, params: {}, path: '/console/payments', fullPath: '/console/payments' }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn(), back: vi.fn() }),
  RouterLink: { template: '<a><slot /></a>' },
}))
vi.mock('@/stores/ui', () => ({ useUiStore: () => uiMock }))
vi.mock('@/stores/session', () => ({ useSessionStore: () => sessionMock }))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: vi.fn(() => Promise.resolve(true)) }) }))
vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
  notifyErrorText: vi.fn(),
}))

import ConsolePaymentsPage from '@/pages/console/ConsolePaymentsPage.vue'
import UsersPanel from '@/components/console/UsersPanel.vue'

beforeEach(() => {
  apiMock.paymentAdminApi.drivers.mockResolvedValue([{ id: 'epay', name: 'epay' }])
  apiMock.paymentAdminApi.listProviders.mockResolvedValue({ providers: [] })
  apiMock.paymentAdminApi.listOrders.mockResolvedValue({ payment_orders: [], total: 0 })
  apiMock.paymentAdminApi.listAttempts.mockResolvedValue({ attempts: [], total: 0 })
  apiMock.paymentAdminApi.listWithdrawals.mockResolvedValue({ withdrawals: [], total: 0 })
  apiMock.usersApi.users.mockResolvedValue({ users: [{ id: 'u1', user: { id: 'u1', username: 'alice', email: 'a@x', is_admin: false, is_active: true, created_at: 0, last_login_at: null }, balance_micros: 0, api_key_count: 0 }], total: 1 })
  apiMock.usersApi.userWallet.mockResolvedValue({ balance: 0, transactions: [], total: 0 })
})

describe('管理两页挂载(支付治理 / 用户面板)', () => {
  it('ConsolePaymentsPage:四 tab 数据源就位并渲染首屏', async () => {
    const wrapper = mountInHost(ConsolePaymentsPage)
    await flushPromises()
    expect(apiMock.paymentAdminApi.drivers).toHaveBeenCalled()
    expect(apiMock.paymentAdminApi.listProviders).toHaveBeenCalled()
    expect(wrapper.text().length).toBeGreaterThan(0)
    // 逐 tab 切换:orders/attempts/withdrawals 三面板的模板与筛选链同批被执行
    const tabs = wrapper.findAll('[role="tab"]')
    expect(tabs.length).toBeGreaterThanOrEqual(4)
    for (const tab of tabs) {
      await tab.trigger('click')
      await flushPromises()
    }
    expect(apiMock.paymentAdminApi.listOrders).toHaveBeenCalled()
  })

  it('UsersPanel:用户列表首屏 + 搜索输入(客户端筛选路径)', async () => {
    const wrapper = mountInHost(UsersPanel)
    await flushPromises()
    expect(apiMock.usersApi.users).toHaveBeenCalled()
    expect(wrapper.text()).toContain('alice')
    const input = wrapper.find('input[type="search"], input[placeholder]')
    if (input.exists()) {
      await input.setValue('ali')
      await flushPromises()
    }
    // 行操作菜单:打开「更多」→ 钱包 / 重置密码两个对话框(菜单走 Portal)
    const triggers = wrapper.findAll('button[aria-label]')
    const more = triggers.find(b => /更多|More|操作|Actions/.test(b.attributes('aria-label') ?? ''))
    if (more) {
      await more.trigger('click')
      await flushPromises()
      const items = [...document.body.querySelectorAll('[role="menuitem"], [data-slot="dropdown-menu-item"]')]
      const walletItem = items.find(el => /钱包|Wallet/.test(el.textContent ?? ''))
      if (walletItem) {
        walletItem.dispatchEvent(new MouseEvent('click', { bubbles: true }))
        await flushPromises()
      }
      const pwd = items.find(el => /重置密码|Reset password/i.test(el.textContent ?? ''))
      if (pwd) {
        pwd.dispatchEvent(new MouseEvent('click', { bubbles: true }))
        await flushPromises()
      }
    }
  })
})
