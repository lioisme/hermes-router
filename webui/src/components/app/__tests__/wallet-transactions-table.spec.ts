import { afterEach, describe, expect, it } from 'vitest'
import { mountInHost } from '@/tests/host'
import { t } from '@/locales'
import { EMPTY_VALUE } from '@/lib/format'
import WalletTransactionsTable from '@/components/app/WalletTransactionsTable.vue'
import type { WalletTxRow } from '@/components/app/WalletTransactionsTable.vue'

/**
 * UNTRITRIUM 批2 B2(WO-131 令③):统一钱包流水表 —— 管理面(交易流水 Tab)与
 * 用户面(钱包页)同件同款:
 * - 列序单源 = 类型→金额→余额→时间→说明(showUser 前置「用户」identity 列);
 * - kind 词条/徽标单源 lib/walletKind;着色单源 lib/tone(红涨绿跌:支出族恒
 *   market-down、收入族恒 market-up,零元也是支出,禁按正负手拼);
 * - created_at 双面异型兜底(admin = epoch 秒 / user = RFC3339);
 * - 说明列 memo→ref_id→EMPTY_VALUE 三级回退;username 缺席回退 user_id。
 */

function row(overrides: Partial<WalletTxRow> = {}): WalletTxRow {
  return {
    id: 1,
    kind: 'usage',
    amount: -0.5,
    balance_after: 9.5,
    memo: '调用扣费',
    ref_id: 'ref-1',
    created_at: 1_700_000_000,
    ...overrides,
  }
}

afterEach(() => {
  document.body.innerHTML = ''
})

describe('WalletTransactionsTable(UNTRITRIUM 批2 B2)', () => {
  it('列序与同表同款:类型/金额/余额/时间/说明 + 行 testid;着色性质方向单源', () => {
    const w = mountInHost(WalletTransactionsTable, {
      props: {
        rows: [
          row(),
          row({ id: 2, kind: 'topup', amount: 3, balance_after: 12.5, memo: '' }),
        ],
      },
    })
    const headers = w.findAll('thead th').map(x => x.text().trim())
    expect(headers).toEqual([
      t('aurum.wallet.colKind'),
      t('aurum.wallet.colAmount'),
      t('aurum.wallet.colBalanceAfter'),
      t('aurum.wallet.colTime'),
      t('aurum.wallet.colMemo'),
    ])
    expect(w.findAll('[data-testid="wallet-tx-row"]').length).toBe(2)
    const rows2 = w.findAll('[data-testid="wallet-tx-row"]')
    // 着色单源:usage 恒 expense(market-down)、topup 恒 income(market-up)
    expect(rows2[0]!.find('.font-mono').classes()).toContain('text-market-down')
    expect(rows2[1]!.find('.font-mono').classes()).toContain('text-market-up')
    // 说明列 memo→ref_id 回退
    expect(w.text()).toContain('调用扣费')
    expect(w.text()).toContain('ref-1')
    w.unmount()
  })

  it('showUser = 管理面形态:前置用户列,username 缺席回退 user_id;双空说明出 EMPTY_VALUE;RFC3339 时间兜底', () => {
    const w = mountInHost(WalletTransactionsTable, {
      props: {
        rows: [
          row({ username: 'alice', user_id: 'u-1' }),
          row({ id: 2, kind: 'adjust', amount: 0, memo: '', ref_id: null, username: null, user_id: 'u-2', created_at: '2026-01-02T03:04:05Z' }),
        ],
        showUser: true,
        caption: 'wallet-ledger',
      },
    })
    const headers = w.findAll('thead th').map(x => x.text().trim())
    expect(headers[0]).toBe(t('platformAccount.ledgerUser'))
    expect(w.text()).toContain('alice')
    expect(w.text()).toContain('u-2')
    // 三级回退末档:双空 → EMPTY_VALUE(禁裸空白)
    expect(w.text()).toContain(EMPTY_VALUE)
    // RFC3339 行经 formatDateTime 轨呈现(原始 ISO 串不裸出)
    expect(w.text()).not.toContain('2026-01-02T03:04:05Z')
    w.unmount()
  })
})
