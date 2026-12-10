import { test, expect } from '@playwright/test'
import { adminApi, adminToken, gotoApp, env, collectConsoleErrors } from '../fixtures/helpers'
import { DOCUMENT_LANGS } from '../../src/locales/langs'

/**
 * J8 钱包(user)。
 * 断言:余额到 DOM 并随核销 +10(alice 种子 25 → 35)+ 流水行浮现 + 全程零控制台错误。
 *
 * 期望串**现算**自 CLDR(不在 e2e 里抄第二份货币形状):STACK_V1 NU-01 起 `formatUsd`
 * 随语种制式,OSMIUM_V1 D7 起显示档 = `narrowSymbol`(业主要求⑥「只显 $」)⇒ zh 档给
 * `$25.00`,不再给消歧形 `US$25.00`。格式化**规则**由
 * `src/lib/__tests__/locale-numbers.spec` 五语判定,本例只判「值到了 DOM」。
 */
const usd = (n: number) => new Intl.NumberFormat(DOCUMENT_LANGS.zh, {
  style: 'currency',
  currency: 'USD',
  currencyDisplay: 'narrowSymbol',
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
}).format(n)

test.describe('J8 钱包余额与兑换', () => {
  test('余额展示 + 兑换码核销', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/wallet')

    const balance = page.getByTestId('wallet-balance')
    await expect(balance).toBeVisible()

    // FULLVALIDATION_V1 D6：**改差值口径**（旧形断绝对值 `usd(25)` ⇒ 恒红）。
    // 依据 = 种子自身的规定（`scripts/validation/lib/seed.mjs` 注资段注释）：
    //   LUTETIUM_V2 令① 起「每次调用按模型计费模式与标准价计费 ∧ 钱包足额」⇒ 钱包
    //   预授权是**全调用**前置；同文件 `:256` 的计费冒烟（alice 调 vm-chat）会真实
    //   扣减初值 ⇒ **读余额的用例一律用差值口径（T5 WAL 组），不受初值影响**。
    // 判据强度不变：仍逐分判定，只是判「+$10.00 增量」而非「等于种子 25」。
    const balanceNum = async () => Number((await balance.innerText()).replace(/[^0-9.]/g, ''))
    const before = await balanceNum()
    expect(before, `余额未到 DOM:${await balance.innerText()}`).toBeGreaterThan(0)

    await page.getByTestId('wallet-redeem-input').fill(env.redeem.code)
    await page.getByTestId('wallet-redeem-submit').click()

    // 兑换成功:余额 +10,topup 流水行浮现
    await expect(balance).toHaveText(usd(before + 10), { timeout: 10_000 })
    await expect(page.getByTestId('wallet-tx-row').first()).toBeVisible()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  // WO-118 令①确权(MOSCOVIUM 令⑦全链已落,本例 = 真网关证据):
  // 设置配置兑换码获取地址/说明 → 钱包兑换板块出 QR 与说明;URL 空 = 板块不渲染。
  test('兑换码获取地址:设置可配 → 钱包 QR + 说明呈现', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const admin = adminApi(page, token)
    const url = 'https://example.com/get-redeem-code'
    const note = '扫码前往兑换码获取页'
    let r = await admin.patch('/api/v1/admin/settings', {
      redeem_code_url: url,
      redeem_code_note: note,
    })
    expect(r.status(), 'admin settings 写入').toBe(200)

    await gotoApp(page, '/wallet')
    const qr = page.getByTestId('wallet-redeem-qr')
    await expect(qr).toBeVisible()
    const img = qr.locator('img')
    await expect(img).toBeVisible()
    // 出码单源 = QrCode 组件(SVG data URL;值 = 配置 URL 经 qrcode 编码)
    const src = await img.getAttribute('src')
    expect(src, 'QR = data:image/svg+xml 载体').toContain('data:image/svg+xml')
    await expect(page.getByTestId('wallet-redeem-note')).toHaveText(note)

    // 清空 URL ⇒ 板块整块不渲染(零新增呈现)
    r = await admin.patch('/api/v1/admin/settings', { redeem_code_url: '' })
    expect(r.status()).toBe(200)
    await gotoApp(page, '/wallet')
    await expect(page.getByTestId('wallet-redeem-qr')).toHaveCount(0)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})

/**
 * **J8b 支付单板块归属**（UNHEXBIUM_V1 W2；第一百五十九次业主令②）：
 * 「钱包界面的支付单板块」迁到「收银台界面的充值意图板块下方」——
 * 钱包页零支付单卡；收银台 = 意图卡在前、支付单卡紧随其后。
 */
test.describe('J8b 支付单板块归位（W2）', () => {
  test('钱包页无支付单卡；收银台意图卡 → 支付单卡', async ({ page }) => {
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
