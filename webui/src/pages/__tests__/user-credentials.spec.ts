import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'

/**
 * FERMIUM_V1 D6/D7(业主令⑦⑧):用户凭证管理页 ——
 *  * 批量管理(令⑦):多选 + BatchToolbar enable/disable/delete → batch API;
 *  * 类型感知提交(令⑧):`credential_acquisition` 手贴集驱动 —— api_key 单输入 /
 *    account_password 双格(账号 + 密码)/ 多类型出选择器;
 *  * 铸造类 flows:扫码 = QrCode 图像(qr_content 不再是裸文本)。
 * 服务端语义由 Rust 集成用例(tests/fermium.rs)负责;本件钉呈现与接线。
 */
const apiMock = vi.hoisted(() => ({
  providerInstancesApi: {
    userInstances: vi.fn(),
    myCredentialsPaged: vi.fn(),
    batchMyCredentials: vi.fn(),
    submitCredential: vi.fn(),
    oauthStart: vi.fn(),
    oauthStartQr: vi.fn(),
    oauthStartSms: vi.fn(),
    oauthComplete: vi.fn(),
    updateCredential: vi.fn(),
    removeCredential: vi.fn(),
  },
}))
const askMock = vi.hoisted(() => vi.fn(() => Promise.resolve(true)))

vi.mock('@/api', () => apiMock)
vi.mock('@/oauth/api', () => ({ oauthApi: { start: vi.fn() }, oauthAdminApi: {} }))
vi.mock('@/oauth/pending', () => ({ setPendingProvider: vi.fn(), getPendingProvider: vi.fn(), clearPendingProvider: vi.fn() }))
vi.mock('@/oauth/composables/useOAuthIdentities', () => ({ useOAuthIdentities: () => ({ identities: [], loading: false, unlink: vi.fn(), refresh: vi.fn() }) }))
vi.mock('@/composables/useConfirm', () => ({ useConfirm: () => ({ ask: askMock }) }))
vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
  notifyErrorText: vi.fn(),
}))

import CredentialsPage from '@/pages/user/CredentialsPage.vue'
import CredentialCreatePage from '@/pages/user/CredentialCreatePage.vue'

/** 添加凭证 = 独立创建页(2026-12-15 令⑤);表单测试直接挂该页。 */
async function mountCreate() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/credentials', component: { template: '<div />' } },
      { path: '/credentials/new', component: { template: '<div />' } },
    ],
  })
  await router.push('/credentials/new')
  await router.isReady()
  const w = mountInHost(CredentialCreatePage, { attachTo: document.body, global: { plugins: [router] } })
  await flushPromises()
  return w
}

/** custom 驱动实例:COPERNICIUM S02 令⑱收口后 = api_key 单手贴声明 */
const instance = {
  id: 1,
  slug: 'demo',
  display_name: 'Demo Provider',
  driver_name: 'custom',
  protocols: ['openai-completions'],
  is_active: true,
  is_public: true,
  accepts_paste_credentials: true,
  credential_acquisition_detail: [
    { kind: 'api_key', paste: true, minted: false },
  ],
  credential_schema: [],
}

/** loomy 形态:无手贴 + 扫码/短信双铸造流(QR 图像化被测面) */
const mintedInstance = {
  ...instance,
  id: 2,
  display_name: 'Minted Provider',
  driver_name: 'loomy',
  accepts_paste_credentials: false,
  credential_acquisition_detail: [
    { kind: 'oauth_qr', paste: false, minted: true },
    { kind: 'oauth_sms', paste: false, minted: true },
  ],
  oauth: { id: 'loomy', display_name: 'Loomy', flows: ['qr', 'sms'] },
}

/** TENNESSINE D1(令①):混合驱动(qoder 形态)—— 手贴 Token 兜底 + 设备码授权流,
 *  病根回归钉 = 旧排他 v-if 链令本形态的 OAuth 分支结构性不可达 */
const mixedInstance = {
  ...instance,
  id: 3,
  display_name: 'Qoder CN',
  driver_name: 'qoder-cn',
  credential_acquisition_detail: [
    { kind: 'token', paste: true, minted: false },
    { kind: 'oauth_device_code', paste: false, minted: true },
  ],
  oauth: { id: 'qoder', display_name: 'Qoder', flows: ['device_code'] },
}

const credential = {
  id: 11,
  instance_id: 1,
  instance_display_name: 'Demo Provider',
  label: 'c1',
  auth_method: 'api_key',
  key_hint: 'sk-…abc',
  is_active: true,
  validated_at: 1_700_000_000,
}

beforeEach(() => {
  askMock.mockClear()
  apiMock.providerInstancesApi.userInstances.mockResolvedValue([instance, mintedInstance])
  apiMock.providerInstancesApi.myCredentialsPaged.mockResolvedValue({ provider_credentials: [credential], total: 1 })
  apiMock.providerInstancesApi.batchMyCredentials.mockResolvedValue({
    action: 'disable', updated: 1, requested: 1, skipped_not_owned: 0,
  })
  apiMock.providerInstancesApi.submitCredential.mockResolvedValue({
    provider_credential: { id: 12 },
  })
  apiMock.providerInstancesApi.oauthStartQr.mockResolvedValue({
    kind: 'qr', flow_id: 'f1', qr_content: 'https://auth.example/qr', status: 'pending',
  })
  apiMock.providerInstancesApi.oauthStartSms.mockResolvedValue({
    kind: 'sms', flow_id: 'f2', phone_hint: '***1234', status: 'pending',
  })
})

describe('CredentialsPage 批量管理 (FERMIUM_V1 D6 令⑦)', () => {
  it('多选 + 批量停用 → batchMyCredentials + 清空选择 + 重取', async () => {
    const w = mountInHost(CredentialsPage)
    await flushPromises()
    // 行勾选(仅一条可见行)
    const rows = w.findAll('[data-slot="table-row"], tbody tr')
    expect(rows.length).toBeGreaterThan(0)
    const checkbox = w.find('tbody input[type="checkbox"], tbody [role="checkbox"]')
    expect(checkbox.exists()).toBe(true)
    await checkbox.trigger('click')
    await flushPromises()
    // BatchToolbar 出现(count=1)并触发 disable。
    // WO-118 令②改判:批量钮恢复文本风 ⇒ 按钮面文案查找(图标化时代的
    // aria-label 查找随批退役)。
    void document.body
    const disableBtn = w.findAll('button').find(b => b.text().trim() === t('batch.disable', { n: 1 }))
    expect(disableBtn, '批量停用钮须在工具条上(文本钮)').toBeTruthy()
    await disableBtn!.trigger('click')
    await flushPromises()
    expect(apiMock.providerInstancesApi.batchMyCredentials).toHaveBeenCalledWith({
      action: 'disable', ids: [credential.id],
    })
    w.unmount()
  })

  it('批量删除走确认框(destructive)并携带 ids', async () => {
    const w = mountInHost(CredentialsPage)
    await flushPromises()
    const checkbox = w.find('tbody input[type="checkbox"], tbody [role="checkbox"]')
    await checkbox.trigger('click')
    await flushPromises()
    // WO-118 令②改判:批量删除钮 = 文本钮查找
    const deleteBtn = w.findAll('button').find(b => b.text().trim() === t('batch.delete', { n: 1 }))
    expect(deleteBtn, '批量删除钮须在工具条上(文本钮)').toBeTruthy()
    await deleteBtn!.trigger('click')
    await flushPromises()
    expect(askMock).toHaveBeenCalled()
    expect(apiMock.providerInstancesApi.batchMyCredentials).toHaveBeenCalledWith({
      action: 'delete', ids: [credential.id],
    })
    w.unmount()
  })
})

describe('CredentialsPage 类型感知提交 (FERMIUM_V1 D7 令⑧;COPERNICIUM S02 令⑱改判)', () => {
  it('双手贴类型出选择器(声明集 > 1;虚构 api_key+cookie 夹具 —— 选择器机制为数据驱动泛化能力,现无真实驱动命中,F-10 登记 G14 复核)', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([
      {
        ...instance,
        driver_name: 'duo-fixture',
        credential_acquisition_detail: [
          { kind: 'api_key', paste: true, minted: false },
          { kind: 'cookie', paste: true, minted: false },
        ],
      },
    ])
    const w = await mountCreate()
    expect(document.body.querySelector('#pc-kind'), '双手贴类型须出类型选择器').toBeTruthy()
    w.unmount()
    document.body.innerHTML = ''
  })

  it('账密轨退役(COPERNICIUM S02 令⑱):提交载荷不含 account_key,auth_method 随声明', async () => {
    const w = await mountCreate()
    // custom 收口后:单声明无选择器、无账号格,密码格直出
    expect(document.body.querySelector('#pc-kind')).toBeNull()
    expect(document.body.querySelector('#pc-account')).toBeNull()
    const key = document.body.querySelector('input#pc-key') as HTMLInputElement | null
    expect(key, '手贴密码格须在弹层中').toBeTruthy()
    key!.value = 'sk-demo-key'
    key!.dispatchEvent(new Event('input', { bubbles: true }))
    await flushPromises()
    const submitBtn = [...document.body.querySelectorAll('button')]
      .find(b => b.textContent?.includes(t('provider.submitCredential')))
    expect(submitBtn).toBeTruthy()
    submitBtn!.click()
    await flushPromises()
    expect(apiMock.providerInstancesApi.submitCredential).toHaveBeenCalledTimes(1)
    const payload = apiMock.providerInstancesApi.submitCredential.mock.calls[0]![1]
    expect(payload).toMatchObject({ auth_method: 'api_key', api_key: 'sk-demo-key' })
    expect(payload).not.toHaveProperty('account_key')
    w.unmount()
    document.body.innerHTML = ''
  })

  it('cookie 单声明:多行文本域原样提交(禁 trim,MENDELEVIUM_V1 D3 令④)', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([
      {
        ...instance,
        credential_acquisition_detail: [{ kind: 'cookie', paste: true, minted: false }],
      },
    ])
    const w = await mountCreate()
    const area = document.body.querySelector('[data-testid="credential-cookie-input"]') as HTMLTextAreaElement | null
    expect(area, 'Cookie 多行文本域须在').toBeTruthy()
    // 空白/换行为语义材料 —— 逐字保真(禁 trim)
    area!.value = '  sid=abc; token=xyz\n'
    area!.dispatchEvent(new Event('input'))
    await flushPromises()
    const submitBtn = [...document.body.querySelectorAll('button')]
      .find(b => b.textContent?.includes(t('provider.submitCredential')))
    expect(submitBtn, '提交钮须在').toBeTruthy()
    submitBtn!.click()
    await flushPromises()
    expect(apiMock.providerInstancesApi.submitCredential).toHaveBeenCalledWith(
      '1',
      expect.objectContaining({
        auth_method: 'cookie',
        api_key: '  sid=abc; token=xyz\n',
      }),
      expect.any(String),
    )
    w.unmount()
    document.body.innerHTML = ''
  })

  it('api_key 类型:单密码格 + auth_method 随提交', async () => {
    const w = await mountCreate()
    // 默认类型 = 声明序第一项 api_key:账密轨退役后无账号格,有密码格
    expect(document.body.querySelector('#pc-account')).toBeNull()
    const key = document.body.querySelector('#pc-key')
    expect(key).toBeTruthy()
    // S06(G7-T3 令⑨):备注格留空语义 = 后端身份材料自动备注(placeholder 提示)
    const label = document.body.querySelector('#pc-label') as HTMLInputElement | null
    expect(label?.getAttribute('placeholder'), '备注格须提示自动备注语义')
      .toBe(t('provider.labelPlaceholder'))
    w.unmount()
    document.body.innerHTML = ''
  })

  it('铸造类(无手贴):扫码按钮出 QrCode 图像;短信流出手机号输入', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([mintedInstance])
    const w = await mountCreate()
    // 粘贴路径不渲染(零手贴声明;弹层挂 teleport —— 查 body)
    await vi.waitFor(() => {
      expect(document.body.querySelector('#pc-key')).toBeNull()
    })
    // 扫码:点按钮 → QrCode 图像(data-testid)
    const qrBtn = [...document.body.querySelectorAll('button')]
      .find(b => b.textContent?.includes(t('provider.oauthStartQr')))
    expect(qrBtn, '扫码按钮须在').toBeTruthy()
    qrBtn!.click()
    // QrCode 动态载入 qrcode 库 + 编码 = 多拍微任务,waitFor 到 img 落位
    expect(apiMock.providerInstancesApi.oauthStartQr).toHaveBeenCalledWith('2', 'loomy', false)
    await vi.waitFor(() => {
      expect(document.body.querySelector('[data-testid="credential-qr-image"]')).toBeTruthy()
    })
    // 短信:手机号输入 + 发起
    const sms = document.body.querySelector('#pc-sms-phone')
    expect(sms, '短信手机号输入须在').toBeTruthy()
    w.unmount()
    document.body.innerHTML = ''
  })

  it('S06(G7-T2 令⑩):发码钮 = 输入框内 trailing 图标钮(aria-label),发码后进冷却', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([mintedInstance])
    const w = await mountCreate()
    const phone = document.body.querySelector('#pc-sms-phone') as HTMLInputElement | null
    expect(phone, '短信手机号输入须在').toBeTruthy()
    phone!.value = '13800000000'
    phone!.dispatchEvent(new Event('input', { bubbles: true }))
    await flushPromises()
    const btn = document.body.querySelector('[data-testid="credential-sms-start"]') as HTMLButtonElement | null
    expect(btn, '发码图标钮须在').toBeTruthy()
    expect(btn!.getAttribute('aria-label'), '图标钮律须挂 aria-label').toBe(t('provider.oauthStartSms'))
    expect(document.body.querySelector('[data-testid="credential-sms-cooldown"]')).toBeNull()
    btn!.click()
    await flushPromises()
    expect(apiMock.providerInstancesApi.oauthStartSms).toHaveBeenCalled()
    expect(
      document.body.querySelector('[data-testid="credential-sms-cooldown"]'),
      '发码后出冷却提示',
    ).toBeTruthy()
    w.unmount()
    document.body.innerHTML = ''
  })

  it('TENNESSINE D1(令①):混合驱动授权主位 + 手贴兜底共存(排他链根修)', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([mixedInstance])
    const w = await mountCreate()
    // 授权主位:发起授权钮(设备码 ∈ hasAuthorizationFlow)+ 主位提示词
    expect(
      [...document.body.querySelectorAll('button')]
        .some(b => b.textContent?.includes(t('provider.oauthStart'))),
      '发起授权钮须在',
    ).toBe(true)
    // 手贴兜底位:Token 密码格**同屏共存**(旧排他链下此面永远不可达)
    expect(document.body.querySelector('#pc-key'), '手贴兜底位须共存').toBeTruthy()
    w.unmount()
    document.body.innerHTML = ''
  })
})

// WO-111 G9-T2(令㉑)改判 WO-123 令④:非开放实例对用户**完全不可见**(后端
// list_public 已滤,前端置灰分支退役);整停(is_active=false)实例如实呈现
// (徽标),选中出「已停用」提示而非提交表单(与后端提交面 404 闸同口径)。
describe('CredentialsPage 实例可见性与停用呈现 (WO-111 G9-T2 令㉑ · WO-123 令④改判)', () => {
  const stoppedInstance = {
    ...instance,
    id: 3,
    display_name: 'Stopped Provider',
    is_active: false,
    is_public: true,
  }

  it('驱动既无 OAuth 流也无手贴面:凭证卡出显式诊断,不再静默空白', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([
      {
        ...instance,
        driver_name: 'unlinked-fixture',
        accepts_paste_credentials: false,
        credential_acquisition_detail: [],
        oauth: null,
      },
    ])
    const w = await mountCreate()
    const notice = document.body.querySelector('[data-testid="credential-method-missing"]')
    expect(notice, '空凭证卡必须是显式诊断而非空白').toBeTruthy()
    expect(document.body.textContent).toContain('unlinked-fixture')
    w.unmount()
    document.body.innerHTML = ''
  })

  it('整停但接收中的实例:可选中(可选性判据 = accepting),出停用提示不渲染提交表单', async () => {
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([stoppedInstance])
    const w = await mountCreate()
    expect(
      document.body.querySelector('[data-testid="credential-instance-stopped"]'),
      '整停实例选中须出停用提示',
    ).toBeTruthy()
    expect(document.body.querySelector('#pc-key'), '整停实例不得渲染提交表单').toBeNull()
    w.unmount()
    document.body.innerHTML = ''
  })

  it('非开放实例不出现在用户侧列表(WO-123 令④),正常实例直选出表单', async () => {
    // 后端 list_public 滤除私有行 ⇒ 前端数据里根本没有 Closed Provider。
    apiMock.providerInstancesApi.userInstances.mockResolvedValue([
      { ...instance, id: 5, display_name: 'Open Provider' },
    ])
    const w = await mountCreate()
    const options = [...document.body.querySelectorAll('[role="option"]')]
    expect(options.some(el => el.textContent?.includes('Closed Provider'))).toBe(false)
    expect(
      document.body.querySelector('#pc-key'),
      '唯一开放实例须被自动选中并出提交表单',
    ).toBeTruthy()
    expect(
      document.body.querySelector('[data-testid="credential-instance-stopped"]'),
    ).toBeNull()
    w.unmount()
    document.body.innerHTML = ''
  })
})

// FILTER_UNIFORMITY:提供商筛选 = 统一 FilterSelect(Popover+Command 单选);
// 选中仍写回 filterInstance、回第一页并按实例重取。
describe('CredentialsPage 提供商筛选 (FilterSelect)', () => {
  it('缺省「全部」;选中实例 → 谓词写回 + 回第一页', async () => {
    const w = mountInHost(CredentialsPage)
    await flushPromises()
    const trigger = w.find('[data-testid="credential-provider-filter"]')
    expect(trigger.exists(), '提供商筛选触发钮必须在位').toBe(true)
    expect(trigger.text().trim()).toBe(t('provider.allProviders'))
    const vm = w.findComponent(CredentialsPage).vm as unknown as {
      filterInstance: string
      credPage: number
    }
    vm.credPage = 3
    const filter = w.findComponent({ name: 'FilterSelect' })
    expect(filter.exists(), '筛选行必须用统一 FilterSelect').toBe(true)
    await filter.vm.$emit('update:modelValue', String(instance.id))
    await flushPromises()
    expect(vm.filterInstance, '选中实例必须写回查询谓词').toBe(String(instance.id))
    expect(vm.credPage, '筛选变更必须回第一页').toBe(1)
    w.unmount()
  })
})

// UNBIOCTIUM 批2(令③,WO-118 令⑤同类钉面):页码/页宽载荷必须写回 state ——
// 旧形 `@update:page="() => run()"` 吞载荷,credPage 恒 1(点页不翻页)。
describe('CredentialsPage 分页器写回 (WO-127 批2 令③)', () => {
  it('update:page 载荷入参 → 下一跳请求带新页号', async () => {
    const w = mountInHost(CredentialsPage)
    await flushPromises()
    apiMock.providerInstancesApi.myCredentialsPaged.mockClear()
    const pager = w.findComponent({ name: 'PagerBar' })
    expect(pager.exists()).toBe(true)
    await pager.vm.$emit('update:page', 3)
    await flushPromises()
    expect(apiMock.providerInstancesApi.myCredentialsPaged.mock.lastCall?.[0]).toBe(3)
    w.unmount()
  })

  it('update:pageSize 载荷入参 → 页宽生效且页码归 1', async () => {
    const w = mountInHost(CredentialsPage)
    await flushPromises()
    apiMock.providerInstancesApi.myCredentialsPaged.mockClear()
    const pager = w.findComponent({ name: 'PagerBar' })
    await pager.vm.$emit('update:pageSize', 50)
    await flushPromises()
    expect(apiMock.providerInstancesApi.myCredentialsPaged.mock.lastCall?.[1]).toBe(50)
    expect(apiMock.providerInstancesApi.myCredentialsPaged.mock.lastCall?.[0]).toBe(1)
    w.unmount()
  })
})
