import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import OAuthProviderEditPage from '@/oauth/pages/OAuthProviderEditPage.vue'
import type { OAuthProviderAdminDto } from '@/api'

/**
 * RHODIUM_V1 D11(业主要求⑪):准入门槛**按平台**。
 *
 * 门槛字段由服务端集中追加到每个平台的 `config_fields`(框架级声明,驱动零具名),
 * 本页只按 kind 泛化渲染 ⇒ 本测试用夹具扮演服务端声明面,验三件事:
 *  ① number/switch 两轨都渲染成真控件(不是被当成文本框静默丢掉);
 *  ② 保存下发的是 **JSON 原生形态**(数字/布尔),不是字符串;
 *  ③ 非整数输入拦下保存并吐司 —— 否则 `NaN` 序列化成 `null` 会被服务端读成
 *     「不限」= 门槛静默放宽(这是真实的 fail-open 面)。
 */

const routeState = vi.hoisted(() => ({ params: {} as Record<string, string> }))
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
  useRoute: () => ({ query: {}, params: routeState.params, path: '/' }),
}))
vi.mock('@/stores/ui', () => ({
  useUiStore: () => ({}),
}))
const updateCalls = vi.hoisted(() => [] as Array<Record<string, unknown> | undefined>)
vi.mock('@/oauth/api', () => ({
  apiErrorMessage: (e: unknown) => String(e),
  oauthAdminApi: {
    list: vi.fn(async () => fixture()),
    reveal: vi.fn(async () => ({ client_secret: 's' })),
    update: vi.fn(async (_p: string, body: Record<string, unknown>) => {
      updateCalls.push(body)
      return fixture()[0]!
    }),
  },
}))

function fixture(): OAuthProviderAdminDto[] {
  return [{
    provider: 'acme',
    kind: 'builtin',
    display_name: 'Acme',
    icon_key: null,
    config_fields: [
      { key: 'base_url', label: 'Instance URL', kind: 'url' },
      { key: 'signup_min_account_age_days', label: 'Signup age', kind: 'number' },
      { key: 'require_verified_email', label: 'Verified email', kind: 'switch' },
    ],
    config: { base_url: 'https://acme.test', signup_min_account_age_days: 30, require_verified_email: true },
    client_id: 'cid',
    has_secret: true,
    is_enabled: true,
    configured: true,
  }]
}

async function mountPage() {
  routeState.params = { provider: 'acme' }
  const w = mount(OAuthProviderEditPage)
  await flushPromises()
  await vi.waitFor(() => expect(w.find('#oauth-field-signup_min_account_age_days').exists()).toBe(true))
  return w
}

describe('OAuthProviderEditPage 按平台门槛 (RHODIUM D11)', () => {
  beforeEach(() => {
    updateCalls.length = 0
    vi.clearAllMocks()
  })

  it('number/switch 轨按声明渲染,并回填服务端现值', async () => {
    const w = await mountPage()
    const age = w.find('#oauth-field-signup_min_account_age_days')
    expect(age.attributes('type'), 'number 声明必须渲染成数字输入').toBe('number')
    expect((age.element as HTMLInputElement).value).toBe('30')
    const email = w.find('#oauth-field-require_verified_email')
    expect(email.attributes('role')).toBe('switch')
    expect(email.attributes('aria-checked'), 'true 必须渲染成开启态').toBe('true')
  })

  it('保存下发 JSON 原生形态(数字/布尔),不是字符串', async () => {
    const w = await mountPage()
    await w.find('form').trigger('submit')
    await flushPromises()
    expect(updateCalls).toHaveLength(1)
    expect(updateCalls[0]!.config).toEqual({
      base_url: 'https://acme.test',
      signup_min_account_age_days: 30,
      require_verified_email: true,
    })
  })

  it('非整数输入拦下保存(fail-open 守卫:绝不下发 NaN)', async () => {
    const w = await mountPage()
    await w.find('#oauth-field-signup_min_account_age_days').setValue('12.5')
    await w.find('form').trigger('submit')
    await flushPromises()
    expect(updateCalls, '脏输入不得触达服务端').toHaveLength(0)
  })

  it('数字档留空 = 显式 0,不走「省略键」路径(config 是整列替换语义)', async () => {
    const w = await mountPage()
    await w.find('#oauth-field-signup_min_account_age_days').setValue('')
    await w.find('form').trigger('submit')
    await flushPromises()
    expect(updateCalls).toHaveLength(1)
    expect((updateCalls[0]!.config as Record<string, unknown>))
      .toMatchObject({ signup_min_account_age_days: 0 })
  })
})
