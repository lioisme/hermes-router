import { test, expect } from '@playwright/test'
import { gotoApp, adminToken, adminApi, waitMailCode, apiLogin, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J3 忘记密码两步流(anon)。
 * 断言:请求码(202 防枚举)→ 收码 → 两遍新密码 → 重置成功跳登录;
 * 新密码可登录(重置确实生效);对不存在账号亦进入第二步(不泄露存在性)。
 * 纪律:使用专用账号,绝不重置 alice 密码(污染 user 旅程)。
 */
test.describe('J3 忘记密码两步流', () => {
  test('重置专用账号密码并可用新密码登录', async ({ page }) => {
    // 邮件 outbox 是 30s tick,waitMailCode 自己就要 45s;算上编排与重置步骤 45s 必误杀。
    test.setTimeout(120_000)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const errors = collectConsoleErrors(page)

    // 编排:专用账号(邮箱已绑定,才能收到重置码)
    const create = await api.post('/api/v1/admin/users', {
      username: 'j3user', password: 'User#12345', email: 'j3user@example.com', email_verified: true,
    })
    expect(create.status(), `建户: ${create.status()}`).toBe(201)

    await gotoApp(page, '/forgot-password')

    // ① 请求码
    await page.locator('#forgot-identifier').fill('j3user')
    await page.getByTestId('forgot-req-submit').click()

    // ② 收码 + 两遍新密码
    const otp = page.locator('[data-input-otp]')
    await expect(otp).toBeVisible()
    const code = await waitMailCode(page, 'j3user@example.com', 6, 45000)
    await otp.fill(code)
    await page.locator('#forgot-password').fill('NewPass#456')
    await page.locator('#forgot-confirm').fill('NewPass#456')
    await page.getByTestId('forgot-reset-submit').click()

    // 成功 → toast + 跳登录页
    await expect(page).toHaveURL(/\/login/, { timeout: 15_000 })
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)

    // 重置生效:新密码可登录
    const relogin = await apiLogin(page, 'j3user', 'NewPass#456')
    expect(relogin.access_token).toBeTruthy()
  })

  test('不存在账号请求码亦进入第二步(202 防枚举)', async ({ page }) => {
    await gotoApp(page, '/forgot-password')
    await page.locator('#forgot-identifier').fill('no-such-user-xyz')
    await page.getByTestId('forgot-req-submit').click()
    // 202 一律:不泄露存在性,界面仍进入第二步(无错误 toast)
    await expect(page.locator('[data-input-otp]')).toBeVisible()
  })
})
