import { flushPromises } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import OAuthProvidersCard from '@/components/oauth/OAuthProvidersCard.vue'
import OAuthProviderEditPage from '@/oauth/pages/OAuthProviderEditPage.vue'
import type { OAuthProviderAdminDto } from '@/api'

/**
 * CHROMA_V1 D5(业主要求⑤「第三方平台要求浏览和编辑分离。列表仅展示列表,
 * 编辑时可以编辑每一个配置。另外密钥要求支持查看」)的行为判据。
 *
 * 三条各钉一件事(全部是**结果**,不是符号存在性):
 *  ① 列表件零输入控件,且列表加载期**一次 reveal 都不发**
 *     (旧形态对每个 `has_secret` 平台 eager 解密 ⇒ N 次请求 + 竞态面);
 *  ② 编辑页把密文**懒取**回填,而慢响应不得覆盖管理员已输入的内容(OG-04 根因);
 *  ③ 编辑页逐字段可写(含 `display_name` —— 旧列表卡根本没有它的控件,
 *     而后端 PUT 一直是可写的)且保存后返回列表。
 */

const PROVIDER: OAuthProviderAdminDto = {
  provider: 'acme',
  kind: 'custom',
  display_name: 'Acme SSO',
  icon_key: null,
  config_fields: [
    { key: 'authorize_url', label: 'Authorize URL', kind: 'url' },
    { key: 'scope', label: 'Scope', kind: 'text' },
  ],
  config: { authorize_url: 'https://id.example/authorize', scope: 'openid' },
  client_id: 'cid-1',
  has_secret: true,
  is_enabled: true,
  configured: true,
}

const calls = vi.hoisted(() => ({
  reveal: 0,
  update: [] as Array<Record<string, unknown>>,
  push: [] as string[],
  revealResolve: null as ((v: { client_secret: string }) => void) | null,
}))

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    oauthProvidersApi: {
      ...original.oauthProvidersApi,
      oauthProviders: vi.fn(async () => [PROVIDER]),
      revealOauthProviderSecret: vi.fn(
        () => new Promise<{ client_secret: string }>((resolve) => {
          calls.reveal += 1
          calls.revealResolve = resolve
        }),
      ),
      updateOauthProvider: vi.fn(async (_p: string, body: Record<string, unknown>) => {
        calls.update.push(body)
        return {
          ...PROVIDER,
          // 声明值只可能是字符串位;对象走 `String()` 会得 `[object Object]`
          ...(typeof body.display_name === 'string' ? { display_name: body.display_name } : {}),
        }
      }),
      // UNTRISEPTIUM_V1 令③:oauthProviderBindings 随绑定列表页退役
    },
  }
})

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn((to: string) => calls.push.push(to)) }),
  useRoute: () => ({ params: { provider: 'acme' }, query: {}, path: '/console/oauth/acme/edit' }),
}))

vi.mock('vue-sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: vi.fn(async () => true) }) }))
vi.mock('@/stores/ui', () => ({
  useUiStore: () => ({}),
}))

function late() {
  calls.reveal = 0
  calls.update.length = 0
  calls.push.length = 0
  calls.revealResolve = null
}

describe('OAuth 治理:列表只读(CHROMA D5)', () => {
  beforeEach(late)

  it('列表零输入控件,且加载期不发任何密文回看请求', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(OAuthProvidersCard)
    await flushPromises()
    expect(w.findAll('input')).toHaveLength(0)
    expect(w.findAll('[data-slot="switch"]')).toHaveLength(1)
    expect(calls.reveal, '列表加载期 eager reveal 禁回潮(编辑页才取)').toBe(0)
    // 只读事实照常呈现:名称 / 类型 / 凭据态 / 状态
    const row = w.get('[data-testid="oauth-row-acme"]')
    expect(row.text()).toContain('Acme SSO')
    expect(row.text()).toContain('acme')
    // IRIDIUM D10(业主要求⑩):编辑/删除收进「更多」钮,绑定面升格为独立页
    // ⇒ 行内既不再有编辑图标钮,也不再有绑定入口(旧三枚裸图标钮 = 图标猜义)。
    expect(row.find('[data-testid="oauth-more-acme"]').exists(), '行菜单触发钮缺失').toBe(true)
    expect(row.find('[data-testid="oauth-edit-acme"]').exists(), '编辑钮不得再常驻行内').toBe(false)
    expect(row.find('[data-testid="oauth-bindings-acme"]').exists(), '绑定入口不得再留在列表卡').toBe(false)
    w.unmount()
  })

  it('启停是即时单键 PATCH,且不回发 is_enabled 之外的字段(ZENITH D16 不回退)', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(OAuthProvidersCard)
    await flushPromises()
    await w.get('[data-slot="switch"]').trigger('click')
    await flushPromises()
    expect(calls.update).toEqual([{ is_enabled: false }])
    w.unmount()
  })
})

describe('OAuth 治理:编辑页(CHROMA D5)', () => {
  beforeEach(late)

  it('逐字段可编辑:声明字段、client_id、展示名都出控件', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(OAuthProviderEditPage)
    await flushPromises()
    expect(w.find('#oauth-display-name').exists()).toBe(true)
    expect(w.find('#oauth-client-id').exists()).toBe(true)
    expect(w.find('input#oauth-field-authorize_url').exists()).toBe(true)
    expect(w.find('input#oauth-field-scope').exists()).toBe(true)
    // 驱动声明的 kind=url 才用 type=url(泛化渲染,零平台具名)
    expect(w.get('input#oauth-field-authorize_url').attributes('type')).toBe('url')
    expect(w.get('input#oauth-field-scope').attributes('type')).toBe('text')
    expect(w.get<HTMLInputElement>('#oauth-client-id').element.value).toBe('cid-1')
    w.unmount()
  })

  it('密钥懒取回填;慢响应不得覆盖管理员已输入的值(OG-04 竞态守卫)', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(OAuthProviderEditPage)
    await flushPromises()
    expect(calls.reveal, '编辑页打开应恰好回看一次').toBe(1)
    const secret = w.get('input#oauth-client-secret')
    // 管理员先动手改
    await secret.setValue('typed-by-admin')
    // 迟到的 reveal 响应此时才落地
    calls.revealResolve?.({ client_secret: 'stale-from-server' })
    await flushPromises()
    expect(w.get<HTMLInputElement>('#oauth-client-secret').element.value)
      .toBe('typed-by-admin')
    w.unmount()
  })

  it('reveal 未落地前不覆盖:直接提交回看值即随载荷发出', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(OAuthProviderEditPage)
    await flushPromises()
    calls.revealResolve?.({ client_secret: 'fresh-secret' })
    await flushPromises()
    expect(w.get<HTMLInputElement>('#oauth-client-secret').element.value).toBe('fresh-secret')
    await w.get('form').trigger('submit')
    await flushPromises()
    const sent = calls.update.at(-1)
    expect(sent).toMatchObject({ client_secret: 'fresh-secret' })
    expect(calls.push.at(-1)).toBe('/console/oauth')
    w.unmount()
  })

  it('改展示名并保存 → PUT 带 display_name 且返回列表(与创建态对称)', async () => {
    setActivePinia(createPinia())
    const w = mountInHost(OAuthProviderEditPage)
    await flushPromises()
    await w.get('#oauth-display-name').setValue('Renamed SSO')
    await w.get('form').trigger('submit')
    await flushPromises()
    expect(calls.update.at(-1)).toMatchObject({ display_name: 'Renamed SSO' })
    expect(calls.push.at(-1), '保存后必须回列表(CREST D4 口径)').toBe('/console/oauth')
    w.unmount()
  })
})
