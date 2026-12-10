import { flushPromises } from '@vue/test-utils'
import { reactive } from 'vue'
import { nextTick } from 'vue'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'

/**
 * 注册邀请码(WO-166 / RUTHENIUM D11):
 *  - `/invite/<码>`(params)与 `/register?invite=<码>`(query)都自动填入;
 *  - 路由切换后 watch 同步新码;
 *  - invite_enabled 关闭时输入框不显示。
 */
const route = reactive<{ params: Record<string, unknown>, query: Record<string, unknown> }>({
  params: { invite: 'ABC' },
  query: {},
})
const config = reactive({ inviteEnabled: true, emailEnabled: false })

vi.mock('vue-router', () => ({
  useRoute: () => route,
  useRouter: () => ({ push: vi.fn() }),
}))

vi.mock('@/stores/session', () => ({
  useSessionStore: () => ({ register: vi.fn(), login: vi.fn() }),
}))

vi.mock('@/stores/public-config', () => ({
  usePublicConfigStore: () => ({
    get inviteEnabled() { return config.inviteEnabled },
    get emailEnabled() { return config.emailEnabled },
    verification: { codeLength: 6, resendIntervalSecs: 60 },
    validationPolicy: {
      usernameMin: 4,
      usernameMax: 32,
      usernameCharset: 'alnum',
      passwordMin: 8,
      passwordMax: 128,
      requireUpper: true,
      requireLower: true,
      requireDigit: true,
      requireSymbol: false,
    },
  }),
}))

vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifyErrorText: vi.fn(),
  notifySuccess: vi.fn(),
}))

import RegisterPage from '@/pages/RegisterPage.vue'

const mountPage = () => mountInHost(RegisterPage, {
  global: {
    stubs: {
      AuthShell: { template: '<div><slot /></div>' },
      RouterLink: true,
      Spinner: true,
    },
  },
})

describe('RegisterPage 邀请码自动填充', () => {
  beforeEach(() => {
    route.params = { invite: 'ABC' }
    route.query = {}
    config.inviteEnabled = true
    config.emailEnabled = false
  })

  it('/invite/ABC 自动填入', async () => {
    const w = mountPage()
    await flushPromises()
    const input = w.get('#reg-invite').element as HTMLInputElement
    expect(input.value).toBe('ABC')
    w.unmount()
  })

  it('/register?invite=ABC 自动填入', async () => {
    route.params = {}
    route.query = { invite: 'ABC' }
    const w = mountPage()
    await flushPromises()
    expect((w.get('#reg-invite').element as HTMLInputElement).value).toBe('ABC')
    w.unmount()
  })

  it('路由后续带码 + watch 归位', async () => {
    const w = mountPage()
    await flushPromises()
    route.params = {}
    route.query = { invite: 'XYZ' }
    await nextTick()
    expect((w.get('#reg-invite').element as HTMLInputElement).value).toBe('XYZ')
    w.unmount()
  })

  it('invite_enabled 关闭 ⇒ 输入框不渲染', async () => {
    config.inviteEnabled = false
    const w = mountPage()
    await flushPromises()
    expect(w.find('#reg-invite').exists()).toBe(false)
    w.unmount()
  })
})
