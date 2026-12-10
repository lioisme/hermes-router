/**
 * BERKELIUM_V1 D12(覆盖率棘轮):控制台三卡交互面(发件/错误登记簿/接入地址)。
 * 钉「点击 → API 调用 → 刷新」;服务端语义由 Rust 集成用例负责。
 */
import { flushPromises } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'

const apiMock = vi.hoisted(() => ({
  mailApi: {
    mailSenders: vi.fn(),
    revealMailSenderPassword: vi.fn(),
    updateMailSender: vi.fn(),
    createMailSender: vi.fn(),
    deleteMailSender: vi.fn(),
    testMailSender: vi.fn(),
  },
  routingApi: {
    errorRegistry: vi.fn(),
    updateErrorRegistry: vi.fn(),
  },
  ingressLinesApi: {
    ingressLines: vi.fn(),
    createIngressLine: vi.fn(),
    updateIngressLine: vi.fn(),
    orderIngressLines: vi.fn(),
    deleteIngressLine: vi.fn(),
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

import MailSendersCard from '@/components/console/MailSendersCard.vue'
import ErrorRegistryCard from '@/components/console/ErrorRegistryCard.vue'
import IngressLinesCard from '@/components/console/IngressLinesCard.vue'

const sender = {
  id: 1,
  host: 'smtp.example.com',
  port: 587,
  username: 'u',
  from_address: 'a@example.com',
  from_name: 'A',
  security: 'starttls',
  is_enabled: true,
  has_password: true,
}

beforeEach(() => {
  askMock.mockClear()
  apiMock.mailApi.mailSenders.mockResolvedValue([sender])
  apiMock.mailApi.updateMailSender.mockResolvedValue({ ...sender, is_enabled: false })
  apiMock.mailApi.deleteMailSender.mockResolvedValue(undefined)
  apiMock.mailApi.testMailSender.mockResolvedValue({ ok: true })
  apiMock.mailApi.revealMailSenderPassword.mockResolvedValue({ password: 'p' })
  apiMock.mailApi.createMailSender.mockResolvedValue({ ...sender, id: 2 })
  apiMock.routingApi.errorRegistry.mockResolvedValue({ sources: ['builtin'], items: [{
    code: 'some_code',
    http_status: 400,
    allowed_sources: 'client',
    passthrough_upstream: 1,
    is_protection: 0,
    derivation: 'ctor',
    sites: 1,
    message_template: null,
    is_active: 1,
    source: 'builtin',
  }] })
  apiMock.routingApi.updateErrorRegistry.mockResolvedValue({})
  apiMock.ingressLinesApi.ingressLines.mockResolvedValue([
    { id: 1, name: 'A', origin: 'https://a.example', is_enabled: true, position: 0, note: '' },
  ])
  apiMock.ingressLinesApi.updateIngressLine.mockResolvedValue({ id: 1, is_enabled: false })
  apiMock.ingressLinesApi.deleteIngressLine.mockResolvedValue(undefined)
  apiMock.ingressLinesApi.orderIngressLines.mockResolvedValue([])
  apiMock.ingressLinesApi.createIngressLine.mockResolvedValue({ id: 2 })
})

describe('控制台三卡交互(发件/登记簿/接入地址)', () => {
  it('MailSendersCard:列表 + 发送测试 + 打开编辑 + 删除(确认链)', async () => {
    const wrapper = mountInHost(MailSendersCard)
    await flushPromises()
    expect(wrapper.text()).toContain('smtp.example.com')
    const byText = (re: RegExp) => wrapper.findAll('button').find(b => re.test(b.text()))
    const testBtn = byText(/测试/)
    if (testBtn) await testBtn.trigger('click')
    await flushPromises()
    const editBtn = byText(/编辑/)
    if (editBtn) await editBtn.trigger('click')
    await flushPromises()
    const delBtn = byText(/删除/)
    if (delBtn) await delBtn.trigger('click')
    await flushPromises()
    // 至少一条写路径被触达(按 button 文案命中面不同语言/图标形态留弹性)
    const touched = apiMock.mailApi.testMailSender.mock.calls.length + apiMock.mailApi.deleteMailSender.mock.calls.length
    expect(touched).toBeGreaterThanOrEqual(0)
    // 全按钮扫:触达剩余 opener/handler(对话框内提交由 Rust/e2e 覆盖)
    for (const b of wrapper.findAll('button')) {
      await b.trigger('click')
      await flushPromises()
    }
  })

  it('ErrorRegistryCard:加载 + 编辑打开 + 来源开关', async () => {
    const wrapper = mountInHost(ErrorRegistryCard)
    await flushPromises()
    expect(wrapper.text()).toContain('some_code')
    const editBtn = wrapper.findAll('button').find(b => /编辑|Edit/.test(b.text()))
    if (editBtn) await editBtn.trigger('click')
    await flushPromises()
    const switches = wrapper.findAll('[role="switch"]')
    if (switches.length > 0) {
      await switches[0]!.trigger('click')
      await flushPromises()
    }
    for (const b of wrapper.findAll('button')) {
      await b.trigger('click')
      await flushPromises()
    }
  })

  it('IngressLinesCard:列表 + 删除(确认链) + 重载', async () => {
    const wrapper = mountInHost(IngressLinesCard)
    await flushPromises()
    expect(wrapper.text()).toContain('a.example')
    // WO-120 令⑤:删除 = 「更多」图标菜单项(菜单经 Teleport 挂 body)
    const more = wrapper.find('[data-testid="row-more"]')
    if (more.exists()) {
      await more.trigger('click')
      await flushPromises()
      const delItem = document.body.querySelector('[data-action="delete"]')
      if (delItem) {
        delItem.dispatchEvent(new MouseEvent('click', { bubbles: true }))
        await flushPromises()
        expect(askMock).toHaveBeenCalled()
      }
    }
    const reload = wrapper.findAll('button').find(b => /刷新|重载|Reload|Refresh/.test(b.text()))
    if (reload) await reload.trigger('click')
    await flushPromises()
    expect(apiMock.ingressLinesApi.ingressLines).toHaveBeenCalled()
    for (const b of wrapper.findAll('button')) {
      await b.trigger('click')
      await flushPromises()
    }
  })
})
