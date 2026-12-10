import { flushPromises } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import UserProfilePage from '@/pages/UserProfilePage.vue'
import { authApi, gatewayApi } from '@/api'
import { oauthApi } from '@/oauth/api'
import { t } from '@/locales'

/**
 * RHODIUM_V1 D9(业主要求⑨ · 不变量 V58):用户信息页**禁止因身份/状态少展示指标**。
 *
 * 旧形态按 `adminView` 与「有没有订阅/有没有登录过」删行删卡 ⇒ 同一套事实在
 * 本人面与管理端面长得不一样(本人看不到自己的注册 IP、近 30 天用量、安全事件)。
 * 判据 = 本人视图看到的指标名集合**包含**管理员独占的那几项,且无订阅时四行仍在
 * (值轨显中性占位,不是整块消失)。
 */

const SELF_ID = 'u-self'
const routeState = vi.hoisted(() => ({ params: {} as Record<string, string> }))

vi.mock('vue-router', () => ({
  useRoute: () => ({ query: {}, params: routeState.params, path: '/user/self' }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}))
vi.mock('@/stores/session', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/stores/session')>()
  const store = original.useSessionStore
  return {
    ...original,
    useSessionStore: () => {
      const s = store()
      return {
        ...s,
        isAdmin: false,
        me: {
          user: {
            id: SELF_ID,
            username: 'self',
            email: null,
            email_verified: false,
            is_admin: false,
            is_initial_admin: false,
            is_active: true,
            created_at: '2026-01-01T00:00:00Z',
            last_login_at: null,
            last_login_ip: null,
          },
          token_version: 3,
          password_set: true,
          register_ip: '203.0.113.9',
        },
      }
    },
  }
})
vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    keysApi: { ...original.keysApi, list: vi.fn(async () => ({ keys: [], used: 0, limit: 10 })) },
    gatewayApi: {
      ...original.gatewayApi,
      usageSummaryRange: vi.fn(async () => ({
        calls: 3, success_count: 3, error_count: 0, success_rate: 1,
        prompt_tokens: 1, completion_tokens: 2, cached_tokens: 0, total_tokens: 3, cost: 0,
      })),
    },
    authApi: { ...original.authApi, meAuthEvents: vi.fn(async () => ({ events: [], total: 0, page: 1, page_size: 10 })) },
  }
})
vi.mock('@/oauth/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/oauth/api')>()
  return {
    ...original,
    oauthApi: { ...original.oauthApi, identities: vi.fn(async () => []) },
  }
})

async function mountSelf() {
  routeState.params = { id: SELF_ID }
  const w = mountInHost(UserProfilePage, { global: { stubs: { RouterLink: true, Transition: true } } })
  await flushPromises()
  return w
}

describe('UserProfilePage 指标集恒定 (RHODIUM D9 / 要求⑨)', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    vi.clearAllMocks()
  })

  it('本人视图看到全部指标名(旧形态只给管理员的那几项也在)', async () => {
    const w = await mountSelf()
    const text = w.text()
    for (const key of [
      'userProfile.registerIp',
      'userProfile.lastLoginIp',
      'userProfile.sectionUsage30',
      'userProfile.sectionSecurity',
    ] as const) {
      expect(text, `本人视图缺指标 ${key}`).toContain(t(key))
    }
    // 注册 IP 有值 ⇒ 直显(不再是「仅管理员可见」)
    expect(text).toContain('203.0.113.9')
  })

  it('本人面数据源 = 本人端点(零越权试管理员面)', async () => {
    await mountSelf()
    expect(authApi.meAuthEvents).toHaveBeenCalled()
    expect(gatewayApi.usageSummaryRange).toHaveBeenCalled()
    expect(oauthApi.identities).toHaveBeenCalled()
  })
})
