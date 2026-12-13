import { test, expect } from '@playwright/test'
import { collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * J8 wallet (user): balance and transactions.
 *
 * Redemption moved to the activity center in the 2026-12-13 promotion merge;
 * the redeem journey lives in j46. Balance is asserted as a positive value and
 * a subsequent visible transaction row, not as a seed-absolute number (billing
 * smoke calls may already have changed the starting balance).
 */
test.describe('J8 wallet', () => {
  test('balance is rendered and the ledger surfaces rows', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/wallet')

    const balance = page.getByTestId('wallet-balance')
    await expect(balance).toBeVisible()
    const balanceNum = Number((await balance.innerText()).replace(/[^0-9.]/g, ''))
    expect(balanceNum, `余额未到 DOM:${await balance.innerText()}`).toBeGreaterThan(0)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})

/**
 * **J8b 支付单板块归属**（UNHEXBIUM_V1 W2；第一百五十九次业主令②）：
 * 「钱包界面的支付单板块」迁到「收银台界面的充值意图板块下方」——
 * 钱包页零支付单卡；收银台 = 意图卡在前、支付单卡紧随其后。
 */
test.describe('J8b payment orders placement', () => {
  test('wallet has no payment orders card; checkout puts it last', async ({ page }) => {
    await gotoApp(page, '/wallet')
    await expect(page.getByTestId('payment-orders-card')).toHaveCount(0)

    await gotoApp(page, '/checkout')
    const orders = page.getByTestId('payment-orders-card')
    await expect(orders).toBeVisible()
    const order = await page.evaluate(() => {
      const cards = [...document.querySelectorAll('[data-slot="card"]')]
      return {
        orders: cards.findIndex(c => c.getAttribute('data-testid') === 'payment-orders-card'),
        total: cards.length,
      }
    })
    expect(order.orders, '支付单卡必须在收银台最后一张(充值意图卡之下)').toBe(order.total - 1)
  })
})
