/**
 * TELLUR_V1 批次四:通道表单按 kind 分支的行为判据(V209 的第四侧 + V211 的呈现半区)。
 *
 * 为什么必须真挂载:这一侧的缺陷形态是「服务端能力齐全而界面上配不出来」——
 * 臂 `TL-01d` 只能钉「四值在册」,钉不住「字段真的按方言出现/消失」与「载荷里
 * params 的键名对不上」。而 kind 走 reka Select,jsdom 开不出浮层(ADR-VA-2 在册),
 * 所以判据一律**经种子行走各档**(编辑态回填即证明分支),不去操作选择器。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { paymentAdminApi } from '@/api'
import type { PaymentProviderAdminDto } from '@/api'
import { t } from '@/locales'

vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { tab: 'providers' }, query: {} }),
  useRouter: () => ({ push: vi.fn() }),
}))

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    paymentAdminApi: {
      ...original.paymentAdminApi,
      listProviders: vi.fn(),
      createProvider: vi.fn(),
      updateProvider: vi.fn(),
      // ASTATINE_V1 D4：编辑回填会调 reveal（双密文列）；未 mock 会在 jsdom 里
      // 挂真实 HTTP，超时 20s 报「测试坏」而不是「实现坏」。
      revealProvider: vi.fn().mockResolvedValue({ secret: 'sk-test', private_key: 'PEM-TEST' }),
    },
  }
})

function provider(over: Partial<PaymentProviderAdminDto>): PaymentProviderAdminDto {
  return {
    id: 1,
    kind: 'gmpay',
    name: 'p',
    api_base_url: 'http://psp.test',
    pid: '9',
    currency: 'usd',
    params: null,
    has_private_key: false,
    network: '',
    token: '',
    notify_allow_cidrs: '',
    enabled: true,
    sort_order: 0,
    created_at: '2026-10-04T00:00:00Z',
    updated_at: '2026-10-04T00:00:00Z',
    ...over,
  }
}

let current: { unmount(): void } | null = null

async function openEdit(p: PaymentProviderAdminDto) {
  vi.mocked(paymentAdminApi.listProviders).mockResolvedValue([p])
  const wrapper = mountInHost(
    await import('@/pages/console/ConsolePaymentsPage.vue').then(m => m.default),
    { attachTo: document.body, global: { stubs: { RouterLink: true, Transition: true } } },
  )
  await vi.waitFor(() => expect(wrapper.findAll('[data-testid="payment-provider-row"]').length).toBe(1))
  // YTTERBIUM_V1 D7(业主令⑦):行操作已收纳进**菜单按钮**(旧形态是 aria-label
  // 直触的并列图标钮)⇒ 先点 `common.moreActions` 触发器,再点菜单项。
  // 弹层正文经 reka Portal 挂 body ⇒ 一律量 document。
  const trigger = wrapper.get(`button[aria-label="${t('common.moreActions')}"]`)
  await trigger.trigger('click')
  const menuItem = [...document.body.querySelectorAll('[role="menuitem"]')]
    .find(el => el.textContent?.includes(t('payment.editAction')))
  expect(menuItem, '菜单项「编辑」未渲染').toBeTruthy()
  // `HTMLElement.click()` 同步派发,返回值非 Promise ⇒ 不接 `await`
  // (eslint `@typescript-eslint/await-thenable`);弹层挂载由下方 `vi.waitFor` 等。
  const menu = menuItem as HTMLElement
  menu.click()
  await vi.waitFor(() => expect(
    document.body.querySelector('[data-slot="dialog-content"]'),
  ).not.toBeNull())
  current = wrapper
  return wrapper
}

/** 弹层正文的取值器:Portal 在 wrapper 子树之外,`wrapper.find` 结构上采不到 */
const q = (sel: string) => document.body.querySelector(sel)
const txt = () => document.body.querySelector('[data-slot="dialog-content"]')?.textContent ?? ''

describe('支付通道表单按 kind 分支(TELLUR 批次四)', () => {
  afterEach(() => {
    // Portal 挂在 body:先卸载实例再清 body,否则弹层节点留在 DOM 里污染下一条用例
    current?.unmount()
    current = null
    document.body.innerHTML = ''
  })

  it('微信档出现应用身份位、证书序列号与私钥多行位,密钥位改说 APIv3 密钥', async () => {
    await openEdit(provider({
      kind: 'wechat',
      currency: 'cny',
      pid: '1688',
      params: { appid: 'wx-app-1', serial_no: 'SN-9' },
      has_private_key: true,
    }))
    const appId = q('#payment-app-id') as HTMLInputElement | null
    expect(appId).not.toBeNull()
    expect(appId?.value).toBe('wx-app-1')
    expect(q('#payment-serial-no')).not.toBeNull()
    // 私钥 = 多行 PEM,编辑表单不回填(明文仅经 E181 reveal 受控回显)⇒ 编辑态「留空 = 保留」
    const pem = q('#payment-private-key')
    expect(pem?.tagName).toBe('TEXTAREA')
    expect(pem?.getAttribute('placeholder')).toBe(t('payment.secretKeep'))
    expect(txt()).toContain(t('payment.secretWechat'))
    // 微信适配器不读 network/token ⇒ 这两行不得出现在它面前(V57 零消费方字段禁令)
    expect(q('#payment-token')).toBeNull()
    expect(q('#payment-network')).toBeNull()
  })

  it('GMPay 档:身份三件不出现,而收款链两行出现并回填(该方言的适配器真读这两列)', async () => {
    await openEdit(provider({ kind: 'gmpay', network: 'TRC20', token: 'USDT' }))
    expect(q('#payment-app-id')).toBeNull()
    expect(q('#payment-serial-no')).toBeNull()
    expect(q('#payment-private-key')).toBeNull()
    expect(txt()).toContain(t('payment.colSecret'))
    expect((q('#payment-token') as HTMLInputElement | null)?.value).toBe('USDT')
    expect((q('#payment-network') as HTMLInputElement | null)?.value).toBe('TRC20')
  })

  it('EPay 档:币种与收款资产同样可配;单填 token 禁用提交,成对后载荷带全三枚', async () => {
    const updated = provider({
      id: 3,
      kind: 'epay',
      currency: 'cny',
      network: 'tron',
      token: 'USDT',
    })
    await openEdit(updated)
    expect(q('#payment-currency')).not.toBeNull()
    expect((q('#payment-token') as HTMLInputElement | null)?.value).toBe('USDT')
    expect((q('#payment-network') as HTMLInputElement | null)?.value).toBe('tron')

    // 清空 network = 半配置 ⇒ 提交禁用（后端同判 400 payment_invalid_asset）
    const net = q('#payment-network') as HTMLInputElement
    net.value = ''
    net.dispatchEvent(new Event('input', { bubbles: true }))
    await new Promise(r => setTimeout(r, 0))
    const submit = q('[data-testid="payment-provider-submit"]') as HTMLButtonElement | null
    expect(submit?.disabled).toBe(true)

    net.value = 'tron'
    net.dispatchEvent(new Event('input', { bubbles: true }))
    await new Promise(r => setTimeout(r, 0))
    const saved = vi.mocked(paymentAdminApi.updateProvider).mockResolvedValue(updated)
    submit?.click()
    await vi.waitFor(() => expect(saved).toHaveBeenCalled())
    const payload = saved.mock.calls[0]?.[1]
    expect(payload?.currency).toBe('cny')
    expect(payload?.token).toBe('USDT')
    expect(payload?.network).toBe('tron')
  })

  it('支付宝档:pid 留空不拦提交(V211:必填位跟着适配器读谁走),载荷带 params.app_id', async () => {
    const updated = provider({
      id: 2,
      kind: 'alipay',
      name: 'ali',
      currency: 'cny',
      pid: '',
      params: { app_id: '2021001' },
      has_private_key: true,
    })
    await openEdit(updated)
    const submit = q('[data-testid="payment-provider-submit"]') as HTMLButtonElement | null
    expect(submit).not.toBeNull()
    // 「留空 pid 不拦提交」= 禁用态本身就是判据(禁用则属性存在,启用则不存在)
    expect(submit?.disabled).toBe(false)
    const saved = vi.mocked(paymentAdminApi.updateProvider).mockResolvedValue(updated)
    submit?.click()
    await vi.waitFor(() => expect(saved).toHaveBeenCalled())
    const payload = saved.mock.calls[0]?.[1]
    expect(payload?.params).toEqual({ app_id: '2021001' })
    // ASTATINE_V1 D4（令④）：私钥已 reveal 回填 ⇒ 载荷带原文，不再用空串「保留」。
    expect(payload?.private_key).toBe('PEM-TEST')
    expect(payload?.secret).toBe('sk-test')
    expect(payload?.kind).toBe('alipay')
  })
})
