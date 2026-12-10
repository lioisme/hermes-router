import { test, expect } from '@playwright/test'
import { adminApi, adminToken, apiLogin, collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * FERRUM_V1 D12(第八十次业主令⑦;AC-26 / AC-27)——提现域 e2e(申请 → 负控 → 打款 → paid)。
 *
 * 判据链(URANIUM_V1 D3 令③改判:「我的提现」清单退役,单状态/凭证归流水
 *  单账本承载 —— 管理面决定时回写 withdraw 流水行说明,Q-3 A):
 *  · AC-26 用户腿:钱包页余额卡「申请提现」按钮 → 表单提交 → 管理端打款
 *    (单 → paid)→ 用户侧钱包流水出现 `withdraw`(提现)行且说明回写打款凭证。
 *  · AC-27 负控:**单活动单** —— 已有未决申请时第二次申请被 409
 *    `withdrawal_active_exists` 拦下,且以本地化文案如实呈现(不是静默失败)。
 *  · 管理面:支付治理台「提现处理」Tab 在册(队列按状态筛选可查到本单)。
 *
 * 口径:打款走 `adminApi`(与 UI 同一条 `POST /admin/withdrawals/{id}/pay` 通路;
 * UI 打款弹层是同一函数的另一副脸)⇒ 用户腿与回显才是本 spec 的 UI 判据重心。
 * 金额取小值(不赌绝对余额:并行旅程会经生产收入改动 alice 余额,读侧只用「行在场」)。
 */
test.describe('j37 提现(申请 → 单活动单负控 → 管理员打款 → 已打款)', () => {
  test('alice 申请并回看;第二条被 409 拦下;admin 打款后单变 paid + 流水提现行', async ({ page }) => {
    test.setTimeout(90_000)
    const errors = collectConsoleErrors(page)
    const admin = adminApi(page, await adminToken(page))
    // UNTRIHEXIUM_V1 令②:提出厂 = 停用(164 播种)⇒ 用例显式开闸(等价管理员动作)
    {
      const put = await admin.patch('/api/v1/admin/settings', { withdraw_enabled: true })
      expect(put.status(), 'admin PUT settings 必须 2xx').toBeGreaterThanOrEqual(200)
    }
    const aliceTok = await apiLogin(page, env.users.user, env.users.password)
    const alice = adminApi(page, aliceTok.access_token)

    // ① 钱包页:提现卡(申请入口)与「我的提现」两卡在屏
    await loginAs(page, env.users.user, env.users.password, '/wallet')
    await expect(page.getByTestId('wallet-withdraw-open'), '提现申请入口缺位').toBeVisible()

    // ② 申请(真表单;金额 USD)
    await page.getByTestId('wallet-withdraw-open').click()
    await page.locator('#wallet-withdraw-amount').fill('1.25')
    await page.getByTestId('wallet-withdraw-submit').click()
    await expect(page.getByText('提现申请已提交'), '提交后未给出成功反馈').toBeVisible()

    const list = await (await alice.get('/api/v1/wallet/withdrawals?page=1&page_size=50')).json()
    const order = list.withdrawals.find((w: { status: string }) => w.status === 'requested')
    expect(order, '申请未落库(API 面读不到 pending 单)').toBeTruthy()

    // URANIUM D3(令③):「我的提现」清单退役 —— UI 零清单行,状态归流水承载
    await expect(page.getByTestId('wallet-withdrawal-row'), '清单行应已退役').toHaveCount(0)

    // ③ 负控(AC-27 单活动单):未决单在案时第二次申请 = 409 → 本地化文案如实呈现
    await page.getByTestId('wallet-withdraw-open').click()
    await page.locator('#wallet-withdraw-amount').fill('0.5')
    await page.getByTestId('wallet-withdraw-submit').click()
    await expect(
      page.getByText('已有进行中的提现申请'),
      '第二条申请未被 409 withdrawal_active_exists 拦下(或未如实呈现)',
    ).toBeVisible()
    await page.getByRole('dialog').getByRole('button', { name: '取消' }).click()

    // ④ 管理端打款(同一条 /admin/withdrawals/{id}/pay 通路)
    const pay = await admin.post(`/api/v1/admin/withdrawals/${order.id}/pay`, { psp_ref: 'e2e-psp' })
    const payText = await pay.text()
    expect(pay.status(), `打款: ${pay.status()} body=${payText.slice(0, 300)}`).toBe(200)
    expect((await pay.json()).withdrawal.status, '打款后单状态').toBe('paid')

    // ⑤ 用户侧回看(重载):钱包流水 withdraw(提现)行在案,且打款凭证已回写
    //    流水说明(Q-3 A 单账本承载;AC-26 收尾腿)
    await page.reload({ waitUntil: 'domcontentloaded' })
    const txRow = page.getByTestId('wallet-tx-row').filter({ hasText: '提现' }).first()
    await expect(txRow, '钱包流水缺 withdraw(提现)行').toBeVisible({ timeout: 10_000 })
    await expect(txRow, '打款凭证未回写流水说明(Q-3 A)').toContainText('e2e-psp')

    // ⑥ 管理面:支付治理台「提现处理」Tab 在册;paid 筛选下可查到本单
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/payments/withdrawals')
    await expect(page.getByTestId('payment-tab-withdrawals'), '提现处理 Tab 缺位').toHaveText('提现处理')
    await page.getByTestId('withdraw-status-filter').click()
    await page.getByRole('option', { name: '已打款' }).click()
    const adminRow = page.getByTestId('withdraw-row').filter({ hasText: order.withdrawal_no })
    await expect(adminRow, '管理端提现队列(paid 筛选)缺本单').toBeVisible({ timeout: 10_000 })
    await expect(adminRow).toContainText('已打款')

    // 409 由页内 fetch 触发 ⇒ 浏览器会记一条资源加载失败(既有白名单口径);其余必须为零。
    const unexpected = errors.filter(e => !e.includes('status of 409'))
    expect(unexpected, `控制台错误: ${unexpected.join(' | ')}`).toHaveLength(0)
  })
})
