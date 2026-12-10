/**
 * BERKELIUM_V1 D4(第九十四次业主令③):OAuth 平台**新建独立页**契约 ——
 * 表单 → create 载荷(含 icon_url)→ 成功返回列表;必填不全不提交。
 */
import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'

const apiMock = vi.hoisted(() => ({ create: vi.fn() }))
vi.mock('@/oauth/api', () => ({ oauthAdminApi: apiMock }))
const pushMock = vi.hoisted(() => vi.fn(() => Promise.resolve()))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: pushMock }) }))

import OAuthProviderCreatePage from '../OAuthProviderCreatePage.vue'

async function fill(wrapper: ReturnType<typeof mountInHost>, iconUrl?: string) {
  await wrapper.get('#oauth-new-provider').setValue('keycloak')
  await wrapper.get('#oauth-new-display_name').setValue('Keycloak')
  if (iconUrl !== undefined) await wrapper.get('#oauth-new-icon_url').setValue(iconUrl)
  await wrapper.get('#oauth-new-authorize_url').setValue('https://idp.example.com/authorize')
  await wrapper.get('#oauth-new-token_url').setValue('https://idp.example.com/token')
  await wrapper.get('#oauth-new-userinfo_url').setValue('https://idp.example.com/userinfo')
  await wrapper.get('#oauth-new-client_id').setValue('cid')
  await wrapper.get('#oauth-new-client_secret').setValue('sec')
}

beforeEach(() => {
  apiMock.create.mockReset()
  pushMock.mockReset()
  apiMock.create.mockResolvedValue({ provider: 'keycloak' })
})

describe('OAuthProviderCreatePage(独立新建页;令③)', () => {
  it('必填齐全 + 图标 URL ⇒ create 载荷正确并返回列表', async () => {
    const wrapper = mountInHost(OAuthProviderCreatePage)
    await fill(wrapper, 'https://cdn.example.com/idp.svg')
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(apiMock.create).toHaveBeenCalledTimes(1)
    const payload = apiMock.create.mock.calls[0]![0] as Record<string, unknown>
    expect(payload.provider).toBe('keycloak')
    expect(payload.display_name).toBe('Keycloak')
    expect(payload.icon_url).toBe('https://cdn.example.com/idp.svg')
    expect(payload.client_id).toBe('cid')
    expect(payload.client_secret).toBe('sec')
    expect((payload.config as Record<string, unknown>).authorize_url).toBe('https://idp.example.com/authorize')
    expect((payload.config as Record<string, unknown>).id_path).toBe('id')
    expect(pushMock).toHaveBeenCalledWith('/console/oauth')
  })

  it('未填图标 ⇒ 载荷不带 icon_url(可选位)', async () => {
    const wrapper = mountInHost(OAuthProviderCreatePage)
    await fill(wrapper)
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    const payload = apiMock.create.mock.calls[0]![0] as Record<string, unknown>
    expect(payload.icon_url).toBeUndefined()
  })

  it('必填不全 ⇒ 提交被拦(零 API 调用、零跳转)', async () => {
    const wrapper = mountInHost(OAuthProviderCreatePage)
    await wrapper.get('#oauth-new-provider').setValue('keycloak')
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(apiMock.create).not.toHaveBeenCalled()
    expect(pushMock).not.toHaveBeenCalled()
  })
})
