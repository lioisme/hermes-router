/**
 * 收银台支付单面板（UNHEXTRIUM W4；第一百六十次业主令⑥）。
 *
 * 锁三件事：① 只按 prop 单号拉单（不读地址栏其它参数 = V-018）；
 * ② settled 终态呈现服务端状态且轮询钮消失；③ 轮询归零**重启**（旧结果页
 * 只跑一次的缺陷不得回归）；④ qrcode 单在站内出码、永不给整页跳入口。
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { t } from '@/locales'

const order = vi.fn()
const cancelOrder = vi.fn()

vi.mock('@/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api')>()),
  paymentApi: {
    order: (...args: unknown[]) => order(...(args as [])),
    cancelOrder: (...args: unknown[]) => cancelOrder(...(args as [])),
  },
}))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: vi.fn() }),
}))

vi.mock('@/stores/session', () => ({
  useSessionStore: () => ({ fetchMe: vi.fn().mockResolvedValue({}) }),
}))

vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
}))

const TOPUP_NO = '018f3c2a7b1d4e5f6a7b8c9d0e1f2a3b'

function topup(status: 'pending' | 'settled' | 'expired') {
  return {
    topup_no: TOPUP_NO,
    purpose: 'topup' as const,
    plan_id: null,
    cycle: null,
    amount_usd: 10,
    currency: 'usd',
    provider_amount: 10,
    fx_rate: null,
    status,
    failure_code: null,
    subscription_id: null,
    price_drift_usd: null,
    expires_at: '2026-10-03T12:00:00Z',
    paid_at: null,
    settled_at: null,
    checkout_url: '',
    checkout_kind: null as 'redirect' | 'qrcode' | null,
  }
}

async function panel() {
  const mod = await import('@/components/app/PaymentOrderPanel.vue')
  const wrapper = mount(mod.default, { props: { topupNo: TOPUP_NO } })
  await vi.waitFor(() => expect(order).toHaveBeenCalled())
  await wrapper.vm.$nextTick()
  return wrapper
}

describe('PaymentOrderPanel（收银台支付单面板）', () => {
  beforeEach(() => {
    order.mockReset()
    cancelOrder.mockReset()
  })

  it('只按 prop 单号查单（V-018：回跳参数不参与判据）', async () => {
    order.mockResolvedValue(topup('pending'))
    const wrapper = await panel()
    expect(order).toHaveBeenCalledTimes(1)
    expect(order.mock.calls[0]?.[0]).toBe(TOPUP_NO)
    expect(wrapper.find('[data-testid="payment-order-status"]').text()).toBe(t('payment.status.pending'))
  })

  it('settled 终态：状态徽标来自服务端，刷新钮消失', async () => {
    order.mockResolvedValue({ ...topup('settled'), settled_at: '2026-10-03T11:00:00Z' })
    const wrapper = await panel()
    expect(wrapper.find('[data-testid="payment-order-status"]').text()).toBe(t('payment.status.settled'))
    expect(wrapper.find('[data-testid="payment-order-refresh"]').exists()).toBe(false)
  })

  it('单不存在 = 中性空态 + 返回入口（不伪造成功）', async () => {
    order.mockRejectedValue(new Error('404'))
    const wrapper = await panel()
    expect(wrapper.text()).toContain(t('payment.orderNotFound'))
    expect(wrapper.text()).not.toContain(t('payment.status.settled'))
    expect(wrapper.find('[data-testid="payment-order-back"]').exists()).toBe(true)
  })

  it('qrcode 形态在站内出码；qrcode 单永不给整页跳入口', async () => {
    order.mockResolvedValue({
      ...topup('pending'),
      checkout_kind: 'qrcode',
      checkout_url: 'weixin://wxpay/bizpayurl?pr=UNHEXTRIUM1',
    })
    const wrapper = await panel()
    await vi.waitFor(() => expect(wrapper.find('[data-testid="payment-order-qr"]').exists()).toBe(true))
    const src = String(wrapper.get('[data-testid="payment-order-qr"]').attributes('src'))
    expect(src.startsWith('data:image/svg+xml;charset=utf-8,')).toBe(true)
    expect(decodeURIComponent(src.split(',').slice(1).join(',')).trim().startsWith('<svg')).toBe(true)
    expect(wrapper.find('[data-testid="payment-order-checkout"]').exists()).toBe(false)
  })

  it('redirect 形态给整页跳 PSP 入口', async () => {
    order.mockResolvedValue({
      ...topup('pending'),
      checkout_kind: 'redirect',
      checkout_url: 'https://psp/pay?sign=1',
    })
    const wrapper = await panel()
    expect(wrapper.find('[data-testid="payment-order-checkout"]').exists()).toBe(true)
  })

  it('轮询归零后重启（2s 间隔持续拉单，不是只跑一次）', async () => {
    vi.useFakeTimers()
    try {
      order.mockResolvedValue(topup('pending'))
      const mod = await import('@/components/app/PaymentOrderPanel.vue')
      const wrapper = mount(mod.default, { props: { topupNo: TOPUP_NO } })
      await flushPromises()
      expect(order).toHaveBeenCalledTimes(1)
      await vi.advanceTimersByTimeAsync(2100)
      await flushPromises()
      expect(order.mock.calls.length).toBeGreaterThanOrEqual(2)
      wrapper.unmount()
    }
    finally {
      vi.useRealTimers()
    }
  })
})
