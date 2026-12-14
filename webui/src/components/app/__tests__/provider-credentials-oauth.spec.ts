import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'

/**
 * TENNESSINE_V1 D2(第一百一十六次业主令①②,立项审计 A4):管理端授权面 ——
 * 平台凭据创建对话框接入共享 UpstreamOAuthFlowPanel(admin 前缀):
 *  * 零手贴驱动(trae 形态)⇒ 授权面板为**唯一**创建入口(旧形态必填假格 +
 *    粘贴创建恒 422 的死端拆除);
 *  * 混合驱动(zcode 形态)⇒ 授权主位 + 手贴兜底共存。
 * 服务端语义(complete 铸造归属提交者)由 Rust 面 complete_common 覆盖;
 * 本件钉呈现与接线。
 */
const apiMock = vi.hoisted(() => ({
  providerInstancesApi: {
    list: vi.fn(),
    get: vi.fn(),
    allCredentialsPaged: vi.fn(),
    drivers: vi.fn(),
    driverCatalog: vi.fn(),
    oauthProviders: vi.fn(),
    adminCreateInstanceCredential: vi.fn(),
    adminUpdateCredential: vi.fn(),
    adminValidateCredential: vi.fn(),
    adminRevealCredential: vi.fn(),
    adminCredentialBalance: vi.fn(),
    oauthStart: vi.fn(),
    oauthComplete: vi.fn(),
  },
}))

vi.mock('@/api', () => apiMock)
vi.mock('@/oauth/api', () => ({ oauthApi: { start: vi.fn() }, oauthAdminApi: {} }))
vi.mock('@/oauth/pending', () => ({ setPendingProvider: vi.fn(), getPendingProvider: vi.fn(), clearPendingProvider: vi.fn() }))
vi.mock('@/oauth/composables/useOAuthIdentities', () => ({ useOAuthIdentities: () => ({ identities: [], loading: false, unlink: vi.fn(), refresh: vi.fn() }) }))
vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifyFromApiError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
  notifyErrorText: vi.fn(),
}))

import ProviderCredentialsPanel from '@/components/app/ProviderCredentialsPanel.vue'

/** trae 形态:零手贴声明 + 直回令牌铸造腿(平台凭证唯一入口被测面) */
const traeDriver = {
  name: 'custom',
  display_name: 'TRAE',
  credential_acquisition_detail: [{ kind: 'oauth_direct_token', paste: false, minted: true }],
}
/** zcode 形态(TENNESSINE_V1 D3 收窄后):单一设备码 + captcha 修饰位,零手贴 */
const zcodeDriver = {
  name: 'custom',
  display_name: 'ZCode',
  credential_acquisition_detail: [
    { kind: 'oauth_device_code', paste: false, minted: true },
    { kind: 'captcha_gated', paste: false, minted: false },
  ],
}

const instance = (id: string, driver: string) => ({
  id,
  slug: id,
  display_name: driver,
  driver_name: driver,
  protocols: [],
  is_active: true,
  is_public: true,
})

beforeEach(() => {
  apiMock.providerInstancesApi.list.mockResolvedValue({
    provider_instances: [instance('pi_t', 'trae'), instance('pi_z', 'zcode')], total: 2,
  })
  apiMock.providerInstancesApi.get.mockImplementation(async (id: string) =>
    instance(id, id === 'pi_t' ? 'custom' : 'custom'))
  apiMock.providerInstancesApi.allCredentialsPaged.mockResolvedValue({ provider_credentials: [], total: 0 })
  apiMock.providerInstancesApi.drivers.mockResolvedValue([traeDriver, zcodeDriver])
  apiMock.providerInstancesApi.driverCatalog.mockResolvedValue({
    drivers: [traeDriver, zcodeDriver],
    total: 2,
    unlinked_drivers: [],
  })
  apiMock.providerInstancesApi.oauthProviders.mockResolvedValue({
    providers: [{ id: 'trae', display_name: 'TRAE (字节)', flows: ['direct_token'] }],
  })
})

describe('ProviderCredentialsPanel 管理端授权面 (TENNESSINE D2)', () => {
  it('UNTRIOCTIUM T12:额度能力驱动详情弹层呈现进度条(能力位通用门,禁 id 特判)', async () => {
    apiMock.providerInstancesApi.allCredentialsPaged.mockResolvedValue({
      provider_credentials: [{
        id: 'crd_1', instance_id: 'pi_z', instance_slug: 'pi_z', instance_display_name: 'custom',
        driver_name: 'custom', channel_id: 7, channel_credential_id: 42, submitter_user_id: 'u',
        submitter_username: 'op', label: 'zq', auth_method: 'oauth_device_code', is_active: true,
        key_hint: '••••abcd', kind: 'key',
      }],
      total: 1,
    })
    const capableDriver = { ...zcodeDriver, capabilities: { list_models: true, query_balance: true } }
    apiMock.providerInstancesApi.drivers.mockResolvedValue([capableDriver])
    apiMock.providerInstancesApi.driverCatalog.mockResolvedValue({
      drivers: [capableDriver],
      total: 1,
      unlinked_drivers: [],
    })
    apiMock.providerInstancesApi.adminCredentialBalance.mockResolvedValue({
      currency: 'tokens', balance: '3000000', total: '15000000',
    })
    const w = mountInHost(ProviderCredentialsPanel, { props: { instanceId: 'pi_z' } })
    await flushPromises()
    // RowActions = 触发器 + 官方 DropdownMenu(redeem-codes.spec 同范式):
    // 先开菜单,再点「查看详情」项
    await w.find('[data-testid="row-more"]').trigger('click')
    await vi.waitFor(() => expect(document.body.querySelector('[role="menuitem"]')).not.toBeNull())
    ;[...document.body.querySelectorAll('[role="menuitem"]')]
      .find(el => el.textContent?.includes(t('provider.credentialDetail')))!
      .dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await flushPromises()
    await flushPromises()
    expect(apiMock.providerInstancesApi.adminCredentialBalance).toHaveBeenCalledWith(7, 42)
    expect(document.body.querySelector('[data-testid="credential-quota-bar"]'))
      .toBeTruthy()
    expect(document.body.textContent).toContain('3000000 / 15000000 tokens')
    // 80% 进度数值呈现
    expect(document.body.textContent).toContain('80%')
    w.unmount()
    document.body.innerHTML = ''
  })

  it('零手贴驱动(trae):授权面板为唯一创建入口,必填假格与提交钮不渲染', async () => {
    const w = mountInHost(ProviderCredentialsPanel, { props: { instanceId: 'pi_t' } })
    await flushPromises()
    await w.get('[data-testid="cred-create"]').trigger('click')
    await flushPromises()
    expect(apiMock.providerInstancesApi.oauthProviders).toHaveBeenCalledWith('pi_t', true)
    // 授权主位:发起授权钮(说明小字已按令⑩退役)
    expect(
      [...document.body.querySelectorAll('button')]
        .some(b => b.textContent?.includes(t('provider.oauthStart'))),
      '发起授权钮须在',
    ).toBe(true)
    // 必填假格与粘贴提交钮拆除(零手贴 ⇒ 粘贴创建恒 422 的死端)
    expect(document.body.querySelector('#cred-create-key')).toBeNull()
    const footer = [...document.body.querySelectorAll('button')]
      .filter(b => b.textContent?.includes(t('common.create')))
    expect(footer, '粘贴提交钮须不在(零手贴)').toHaveLength(0)
    w.unmount()
    document.body.innerHTML = ''
  })

  it('单一授权方式(zcode):仅授权面板,零手贴兜底', async () => {
    apiMock.providerInstancesApi.oauthProviders.mockResolvedValue({
      providers: [{ id: 'zcode', display_name: 'ZCode', flows: ['device_code'] }],
    })
    const w = mountInHost(ProviderCredentialsPanel, { props: { instanceId: 'pi_z' } })
    await flushPromises()
    await w.get('[data-testid="cred-create"]').trigger('click')
    await flushPromises()
    expect(
      document.body.querySelector('#cred-create-key'),
      'TENNESSINE_V1 D3:零手贴 ⇒ 不得渲染手贴格',
    ).toBeNull()
    w.unmount()
    document.body.innerHTML = ''
  })
})

// FILTER_UNIFORMITY:全平台审核的提供商筛选 = 统一 FilterSelect;
// 选中仍写回 filterInstance、回第一页并按实例重取。
describe('ProviderCredentialsPanel 提供商筛选 (FilterSelect)', () => {
  it('缺省「全部」;选中实例 → 查询谓词下发 + 回第一页', async () => {
    const w = mountInHost(ProviderCredentialsPanel, { props: { instanceId: null } })
    await vi.waitFor(() => expect(apiMock.providerInstancesApi.list).toHaveBeenCalled())
    await vi.waitFor(() => expect(apiMock.providerInstancesApi.allCredentialsPaged).toHaveBeenCalled())
    await flushPromises()
    apiMock.providerInstancesApi.allCredentialsPaged.mockClear()
    const trigger = w.find('[data-testid="provider-credentials-provider-filter"]')
    expect(trigger.exists(), '提供商筛选触发钮必须在位').toBe(true)
    expect(trigger.text().trim()).toBe(t('provider.allProviders'))
    const filter = w.findComponent({ name: 'FilterSelect' })
    expect(filter.exists(), '筛选行必须用统一 FilterSelect').toBe(true)
    const vm = w.findComponent(ProviderCredentialsPanel).vm as unknown as { filterInstance: string }
    await filter.vm.$emit('update:modelValue', 'pi_t')
    await flushPromises()
    expect(vm.filterInstance, '选中实例必须写回查询谓词').toBe('pi_t')
    await vi.waitFor(() => {
      const params = apiMock.providerInstancesApi.allCredentialsPaged.mock.lastCall?.[0] as Record<string, unknown> | undefined
      expect(params?.instance_uid, '选中实例必须作为查询谓词下发').toBe('pi_t')
      expect(params?.page, '筛选变更必须回第一页').toBe(1)
    })
    w.unmount()
  })
})

// UNBIOCTIUM 批2(令③,WO-118 令⑤同类钉面):页码/页宽载荷必须写回 state ——
// 旧形 `@update:page="() => run()"` 吞载荷,credPage 恒 1(点页不翻页)。
describe('ProviderCredentialsPanel 分页器写回 (WO-127 批2 令③)', () => {
  it('update:page 载荷入参 → 下一跳请求带新页号', async () => {
    const w = mountInHost(ProviderCredentialsPanel, { props: { instanceId: 'pi_t' } })
    await flushPromises()
    apiMock.providerInstancesApi.allCredentialsPaged.mockClear()
    const pager = w.findComponent({ name: 'PagerBar' })
    expect(pager.exists()).toBe(true)
    await pager.vm.$emit('update:page', 2)
    await flushPromises()
    const params = apiMock.providerInstancesApi.allCredentialsPaged.mock.lastCall?.[0] as Record<string, unknown>
    expect(params.page).toBe(2)
    w.unmount()
  })

  it('update:pageSize 载荷入参 → 页宽生效且页码归 1', async () => {
    const w = mountInHost(ProviderCredentialsPanel, { props: { instanceId: 'pi_t' } })
    await flushPromises()
    apiMock.providerInstancesApi.allCredentialsPaged.mockClear()
    const pager = w.findComponent({ name: 'PagerBar' })
    await pager.vm.$emit('update:pageSize', 50)
    await flushPromises()
    const params = apiMock.providerInstancesApi.allCredentialsPaged.mock.lastCall?.[0] as Record<string, unknown>
    expect(params.page_size).toBe(50)
    expect(params.page).toBe(1)
    w.unmount()
  })
})
