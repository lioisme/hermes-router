import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import { flushPromises } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import zh from '@/locales/zh'

/**
 * AMERICIUM_V1 D3(第九十二次业主令③):余额卡双按钮词面与启停感知。
 *
 * 判据:
 *  - 按钮文案 = 「充值」「提现」,不是「申请提现」(弹层标题仍可为「申请提现」);
 *  - `topup_enabled`/`withdraw_enabled` = false ⇒ 对应按钮 disabled + hint 可见;
 *  - 启用态 ⇒ 按钮可点、hint 不渲染。
 */
const entry = vi.hoisted(() => ({ topup: true, withdraw: true }))
const push = vi.hoisted(() => vi.fn())

vi.mock('@/stores/public-config', () => ({
  usePublicConfigStore: () => ({
    publicConfig: {
      get topup_enabled() { return entry.topup },
      get withdraw_enabled() { return entry.withdraw },
    },
  }),
}))

vi.mock('@/stores/session', () => ({
  useSessionStore: () => ({ patchMe: vi.fn() }),
}))

vi.mock('@/stores/ui', () => ({
  useUiStore: () => ({ listPageSize: 20 }),
}))

vi.mock('vue-router', () => ({
  useRouter: () => ({ push }),
}))

vi.mock('@/lib/notify', () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notifyWarn: vi.fn(),
}))

vi.mock('@/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api')>()),
  gatewayApi: {
    wallet: vi.fn(async () => ({ balance: 12.5 })),
    walletTransactions: vi.fn(async () => ({ transactions: [], total: 0 })),
    walletRedeem: vi.fn(),
    requestWithdrawal: vi.fn(),
  },
}))

vi.mock('@/composables/useAsyncData', () => ({
  useAsyncData: () => ({
    data: ref({ transactions: [], total: 0 }),
    loading: ref(false),
    error: ref(null),
    loadedOnce: ref(true),
    phase: computed(() => 'ready'),
    listLength: computed(() => 0),
    run: vi.fn(async () => {}),
    patchItem: vi.fn(() => true),
    applySnapshot: vi.fn(async () => {}),
    removeItem: vi.fn(() => true),
  }),
}))

async function mountWallet() {
  const mod = await import('@/pages/WalletPage.vue')
  const wrapper = mountInHost(mod.default, { global: { stubs: { RouterLink: true } } })
  await flushPromises()
  return wrapper
}

describe('WalletPage 余额卡双按钮 (AMERICIUM D3 令③)', () => {
  beforeEach(() => {
    entry.topup = true
    entry.withdraw = true
    push.mockClear()
  })

  it('gift-code redemption moved out: wallet links to the activity center', async () => {
    const wrapper = await mountWallet()
    expect(wrapper.find('[data-testid="wallet-redeem-input"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="wallet-redeem-qr"]').exists()).toBe(false)
    await wrapper.get('[data-testid="wallet-redeem-link"]').trigger('click')
    expect(push).toHaveBeenCalledWith('/rewards')
    wrapper.unmount()
  })

  it('词面 = 充值 / 提现;弹层标题保留「申请提现」', async () => {
    const wrapper = await mountWallet()
    expect(wrapper.get('[data-testid="wallet-topup-open"]').text()).toBe(t('wallet.topupAction'))
    expect(wrapper.get('[data-testid="wallet-withdraw-open"]').text()).toBe(t('wallet.withdrawAction'))
    expect(t('wallet.withdrawAction')).not.toBe(t('wallet.withdrawTitle'))
    // 词面真值按中文词典钉死(其余四语由 i18n.spec 的键集/值级门禁守)
    expect(zh.wallet.withdrawAction).toBe('提现')
    expect(zh.wallet.withdrawTitle).toBe('申请提现')
    wrapper.unmount()
  })

  it('双启停关闭 ⇒ 按钮不渲染(WO-118 令⑥)；解释性停用字样已退役(W4 令④)', async () => {
    entry.topup = false
    entry.withdraw = false
    const wrapper = await mountWallet()
    expect(wrapper.find('[data-testid="wallet-topup-open"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="wallet-withdraw-open"]').exists()).toBe(false)
    // UNHEXBIUM W4:「管理员已停用…请联系管理员」属描述性文本,整键退役(布局自解释)
    expect(wrapper.find('[data-testid="wallet-topup-disabled-hint"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="wallet-withdraw-disabled-hint"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('启用态 ⇒ 按钮可点', async () => {
    const wrapper = await mountWallet()
    expect(wrapper.get('[data-testid="wallet-topup-open"]').attributes('disabled')).toBeUndefined()
    expect(wrapper.get('[data-testid="wallet-withdraw-open"]').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('[data-testid="wallet-topup-disabled-hint"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="wallet-withdraw-disabled-hint"]').exists()).toBe(false)
    wrapper.unmount()
  })
})
