import { afterEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { platformAccountApi } from '@/api'
import { t } from '@/locales'
import type { AdminWalletTransaction } from '@/api'

/**
 * UNTRINILIUM_V1 D3(令⑤)建;UNTRITRIUM 批2 Q2 改名:交易流水面板 ——
 * - 挂载即拉取(筛选/翻页即查;Tab 懒挂载 = 首次进入才拉数据);
 * - kind 呈现单源 = `lib/walletKind`(徽标变体 + 词条),金额 = `formatSignedUsd`
 *   (性质方向:usage 恒「-」、topup 恒「+」,禁按正负手拼前缀);
 * - username 缺席回退 user_id;用户名筛选下推服务端并回第一页;空数据出空态。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    platformAccountApi: {
      ...original.platformAccountApi,
      allTransactions: vi.fn(),
    },
  }
})

import PlatformWalletLedgerPanel from '@/components/console/PlatformWalletLedgerPanel.vue'

const mocked = vi.mocked(platformAccountApi.allTransactions)

function row(overrides: Partial<AdminWalletTransaction> = {}): AdminWalletTransaction {
  return {
    id: 1,
    user_id: 'u-1',
    username: 'alice',
    kind: 'usage',
    amount: -0.5,
    balance_after: 9.5,
    ref_id: 'ref-1',
    memo: '调用扣费',
    created_at: 1_700_000_000,
    ...overrides,
  }
}

afterEach(() => {
  document.body.innerHTML = ''
  mocked.mockReset()
})

describe('PlatformWalletLedgerPanel(WO-129 令⑤)', () => {
  it('挂载即拉取并呈现用户/类型/带符号金额;username 缺席回退 user_id', async () => {
    mocked.mockResolvedValue({
      transactions: [
        row(),
        row({ id: 2, username: null, user_id: 'u-2', kind: 'topup', amount: 3, balance_after: 12.5, memo: '' }),
      ],
      total: 2,
      page: 1,
      page_size: 50,
    })
    const w = mountInHost(PlatformWalletLedgerPanel)
    await vi.waitFor(() => expect(mocked).toHaveBeenCalled())
    await vi.waitFor(() => {
      expect(w.text()).toContain('alice')
      expect(w.text()).toContain('u-2')
      // 性质方向单源:usage 恒「-」、topup 恒「+」(零正负手拼)
      expect(w.text()).toContain('-$0.50')
      expect(w.text()).toContain('+$3.00')
    })
    w.unmount()
  })

  it('用户名筛选下推服务端并回第一页;空命中出空态', async () => {
    mocked.mockResolvedValue({ transactions: [], total: 0, page: 1, page_size: 50 })
    const w = mountInHost(PlatformWalletLedgerPanel)
    await vi.waitFor(() => expect(mocked).toHaveBeenCalled())
    mocked.mockClear()
    const input = w.find('input[data-testid="platform-ledger-search"]')
    await input.setValue('bob')
    await input.trigger('change')
    await vi.waitFor(() => {
      expect(mocked).toHaveBeenCalledWith(expect.objectContaining({ q: 'bob', page: 1 }))
    })
    expect(w.text()).toContain(t('platformAccount.emptyLedger'))
    w.unmount()
  })
})
