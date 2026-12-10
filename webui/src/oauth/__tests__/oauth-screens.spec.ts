import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { nextTick } from 'vue'
import OAuthButtonGroup from '@/components/oauth/OAuthButtonGroup.vue'
import OAuthIdentitiesCard from '@/components/oauth/OAuthIdentitiesCard.vue'
import OAuthAdminPage from '@/oauth/pages/OAuthAdminPage.vue'
import { t } from '@/locales'
import { calls, dirState, linkedRow } from './oauth-screens-harness'

/**
 * VANTAGE_V1 D6–D9(REQ-04 验收面):OAuth 独立界面与域组件工厂化契约。
 *
 * 断言取向 = **业主可见结果**(能不能看见全部启用平台、能不能绑定/解绑、
 * 有没有第二份实现),而非组件名存在性:
 *  - VO-05:发起一律经域内 `oauthApi.*`(登录页不再自拼 `authApi.oauthStart`);
 *  - VO-11:互联页单请求拿「可用平台 ∪ 本人绑定」(未绑定平台必须可见可绑);
 *  - VO-06:绑定/解绑/刷新唯一实现 = 域组件(只读态零动作);
 *  - VO-09:管理页绑定面分页可读;
 *  - V12:写后必吐司;行级就地更新 ⇒ 目录端点仅被调用一次(零整表重取)。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  const { calls: c, directoryRows: rows } = await import('./oauth-screens-harness')
  return {
    ...original,
    authApi: {
      ...original.authApi,
      oauthDirectory: vi.fn(async () => {
        c.directory()
        // OBSIDIAN_V2 要求⑩:目录响应 = { providers, unbind_enabled }(解绑能力位同源)
        return { providers: rows, unbindEnabled: dirState.unbindEnabled }
      }),
      oauthStart: vi.fn(async (p: string) => {
        c.start(p)
        return { authorize_url: `https://acme.test/authorize/${p}` }
      }),
      oauthLinkStart: vi.fn(async (p: string, pw?: string) => {
        c.linkStart(p, pw)
        return { authorize_url: `https://acme.test/authorize/${p}` }
      }),
      oauthUnbind: vi.fn(async (p: string) => c.unbind(p)),
      oauthProfileRefresh: vi.fn(async () => linkedRow.identity),
    },
    settingsApi: {
      ...original.settingsApi,
      settings: vi.fn(async () => {
        c.settings()
        return {
          oauth_signup_enabled: true,
          oauth_state_ttl_secs: 600,
          updated_at: '2026-09-19T00:00:00Z',
        }
      }),
      updateSettings: vi.fn(async (body: Record<string, unknown>) => {
        c.updateSettings(body)
        return {
          oauth_signup_enabled: true,
          oauth_state_ttl_secs: 600,
          updated_at: '2026-09-19T00:00:00Z',
        }
      }),
    },
    oauthProvidersApi: {
      ...original.oauthProvidersApi,
      oauthProviders: vi.fn(async () => [
        {
          provider: 'acme',
          kind: 'builtin',
          display_name: 'Acme',
          icon_key: null,
          config_fields: [],
          config: {},
          client_id: 'cid',
          has_secret: true,
          is_enabled: true,
          configured: true,
        },
      ]),
      revealOauthProviderSecret: vi.fn(async () => ({ client_secret: 's' })),
      // UNTRISEPTIUM_V1 令③:oauthProviderBindings 随绑定列表页退役
    },
  }
})

vi.mock('vue-sonner', async () => {
  const { calls: c } = await import('./oauth-screens-harness')
  return {
    toast: { success: (...a: unknown[]) => c.toastSuccess(...a), error: vi.fn() },
  }
})

vi.mock('@/composables/useConfirm', () => ({
  useConfirm: () => ({ ask: vi.fn(async () => true) }),
}))

// 声明面(ui store)= 互联目录同源;mock 掉公共配置拉取,呈现零网络依赖
vi.mock('@/stores/public-config', () => ({
  usePublicConfigStore: () => ({
    oauthProviders: [
      { id: 'acme', display_name: 'Acme', icon_key: null, kind: 'builtin' },
      { id: 'other', display_name: 'Other', icon_key: null, kind: 'builtin' },
    ],
    oauthProviderIds: ['acme', 'other'],
    // 与真 store 同形:display_name 优先(公共配置域单源行为的镜像)
    oauthProviderLabel: (id: string) => id === 'acme' ? 'Acme' : 'Other',
  }),
}))

/** IRIDIUM D10:绑定页唯一输入 = 路由段 `:provider` ⇒ 用可写桩喂参 */
const routeState = vi.hoisted(() => ({ params: {} as Record<string, string> }))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
  useRoute: () => ({ query: {}, params: routeState.params, path: '/' }),
}))

async function mountCard() {
  const wrapper = mountInHost(OAuthIdentitiesCard)
  await vi.waitFor(() => {
    expect(wrapper.findAll('[data-testid^=oauth-row-]')).toHaveLength(2)
  })
  return wrapper
}

beforeEach(() => {
  document.body.innerHTML = ''
  for (const spy of Object.values(calls)) spy.mockClear()
})

describe('OAuthButtonGroup(VANTAGE D9 / VO-05)', () => {
  it('starts-through-domain-api: 点击经域内 oauthApi.start 发起', async () => {
    const wrapper = mountInHost(OAuthButtonGroup)
    const btn = wrapper.find('[data-testid="oauth-login-acme"]')
    expect(btn.exists()).toBe(true)
    await btn.trigger('click')
    await vi.waitFor(() => expect(calls.start).toHaveBeenCalledWith('acme'))
    wrapper.unmount()
  })
})

describe('OAuthIdentitiesCard(VANTAGE D7 / VO-11 / VO-06)', () => {
  it('directory-single-source: 未绑定平台仍可见并给出绑定 CTA(零前端 join)', async () => {
    const wrapper = await mountCard()
    expect(calls.directory).toHaveBeenCalledTimes(1)
    expect(wrapper.text()).toContain('Acme')
    expect(wrapper.text()).toContain('Other')
    expect(wrapper.find('[data-testid="oauth-row-acme"]').text()).toContain(t('oauth.groupLinked'))
    expect(wrapper.find('[data-testid="oauth-row-other"] [data-testid="oauth-bind"]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('unbind-patches-row: 确认后解绑并就地降级,不整表重取(V12 + 零闪烁)', async () => {
    const wrapper = await mountCard()
    await wrapper.find('[data-testid="oauth-row-acme"] [data-testid="oauth-unbind"]').trigger('click')
    await vi.waitFor(() => expect(calls.unbind).toHaveBeenCalledWith('acme'))
    expect(calls.toastSuccess).toHaveBeenCalled()
    expect(calls.directory).toHaveBeenCalledTimes(1)
    // SEABORGIUM D2:解绑后该平台在单一台账内**就地降级为可关联**(状态徽标翻转
    // 为「可关联」+ 该行出现绑定主按钮;旧两段分组卡网格随表格化退役)。
    await vi.waitFor(() => {
      expect(
        wrapper.find('[data-testid="oauth-row-acme"] [data-testid="oauth-bind"]').exists(),
        '解绑后 acme 行必须出现绑定主按钮',
      ).toBe(true)
      expect(
        wrapper.find('[data-testid="oauth-row-acme"]').text(),
      ).toContain(t('oauth.groupAvailable'))
    })
    wrapper.unmount()
  })

  it('unbind-gate-off-hides-entry(OBSIDIAN_V2 要求⑩):总闸关闭时互联页无解绑入口', async () => {
    dirState.unbindEnabled = false
    try {
      const wrapper = await mountCard()
      expect(wrapper.find('[data-testid="oauth-row-acme"] [data-testid="oauth-unbind"]').exists()).toBe(false)
      // 绑定入口不受本闸影响(关的是「解绑」,不是「绑定」)
      expect(wrapper.find('[data-testid="oauth-row-other"] [data-testid="oauth-bind"]').exists()).toBe(true)
      wrapper.unmount()
    }
    finally {
      dirState.unbindEnabled = true
    }
  })

  it('bind-collects-current-password: 有密码账号绑定前验当前密码', async () => {
    const wrapper = await mountCard()
    await wrapper.find('[data-testid="oauth-row-other"] [data-testid="oauth-bind"]').trigger('click')
    await nextTick()
    // Reka Dialog = Portal 渲染到 body(与 redeem-codes.spec 同法取节点)
    const input = document.body.querySelector<HTMLInputElement>('#oauth-link-pw')
    expect(input).not.toBeNull()
    input!.value = 'Passw0rd8'
    input!.dispatchEvent(new Event('input', { bubbles: true }))
    await nextTick()
    document.body.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    await vi.waitFor(() => expect(calls.linkStart).toHaveBeenCalledWith('other', 'Passw0rd8'))
    wrapper.unmount()
  })

  it('readonly-mode-renders-no-actions: 只读态(管理员看他人)零绑定/解绑入口', async () => {
    const wrapper = mountInHost(OAuthIdentitiesCard, {
      props: { readonly: true, identities: [linkedRow.identity] },
    })
    await vi.waitFor(() => expect(wrapper.text()).toContain('octocat'))
    expect(wrapper.find('[data-testid="oauth-bind"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="oauth-unbind"]').exists()).toBe(false)
    // 只读态不自行取目录(数据源 = 管理端单用户详情)
    expect(calls.directory).not.toHaveBeenCalled()
    wrapper.unmount()
  })
})

describe('OAuthAdminPage(VANTAGE D8 / VO-09)', () => {
  it('governance-prefilled:授权流程参数与注册总闸回显真实值', async () => {
    const wrapper = mountInHost(OAuthAdminPage, {
      global: { stubs: { RouterLink: true, Transition: true } },
    })
    await vi.waitFor(() => expect(wrapper.find('#oauth-state-ttl').exists()).toBe(true))
    expect((wrapper.find('#oauth-state-ttl').element as HTMLInputElement).value).toBe('600')
    // RHODIUM D11(要求⑪):账号年龄门槛改按平台 ⇒ 治理页不再有全局输入
    expect(wrapper.find('#oauth-signup-age').exists(), '全局账号年龄输入禁回潮').toBe(false)
    expect(wrapper.find('#oauth-sub-age').exists(), '全局订阅年龄输入禁回潮').toBe(false)
    // IRIDIUM D10:绑定面已升格为独立页 ⇒ 治理页不再持有名单入口
    expect(wrapper.find('[data-testid="oauth-bindings-acme"]').exists(), '对话框形态禁回潮').toBe(false)
    // OSMIUM_V1 D13(业主要求⑪「通用设置在第三方平台列表上方」):序 = 行为判据。
    // 量**文档序**而非 class 名:重排 DOM 才红,加个 class 骗不过去。
    const governance = wrapper.find('#oauth-state-ttl').element
    const listRow = wrapper.find('[data-testid="oauth-row-acme"]').element
    expect(
      governance.compareDocumentPosition(listRow) & Node.DOCUMENT_POSITION_FOLLOWING,
      '平台清单必须排在通用设置(state TTL / 注册总闸)之后',
    ).toBeTruthy()
    wrapper.unmount()
  })
})
