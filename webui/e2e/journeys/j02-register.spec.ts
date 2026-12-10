import { test, expect } from '@playwright/test'
import { gotoApp, adminToken, adminApi, waitMailCode, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J2 注册两步流(anon)。
 * 断言:开启邮箱验证后,注册 → 发验证码 → 录码验证 → 自动登录进工作台;
 * 全程零控制台错误;验证码策略槽位数随 settings。
 */
test.describe('J2 注册两步流', () => {
  test('注册 → 邮箱验证码 → 自动登录进工作台', async ({ page }) => {
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const errors = collectConsoleErrors(page)

    // 编排:开启邮箱验证(email_enabled 缺省已 true,故仅需开验证开关)
    const enable = await api.patch('/api/v1/admin/settings', { email_enabled: true, email_verification_enabled: true })
    expect(enable.status(), `开邮箱验证: ${enable.status()}`).toBe(200)

    try {
      await gotoApp(page, '/register')

      // ① 表单步:四项输入齐备(email 字段随 email_enabled 渲染)
      await page.locator('#reg-username').fill('j2user')
      await page.locator('#reg-email').fill('j2user@example.com')
      await page.locator('#reg-password').fill('User#12345')
      await page.locator('#reg-confirm').fill('User#12345')
      await page.getByTestId('register-submit').click()

      // ② 验证码步:OTP 槽出现(槽位数随 settings code_length)
      const otp = page.locator('[data-input-otp]')
      await expect(otp).toBeVisible()

      const code = await waitMailCode(page, 'j2user@example.com')
      await otp.fill(code)
      await page.getByTestId('register-verify-submit').click()

      // 验证通过 → 自动登录 → /dashboard 重定向 /usage
      await expect(page).toHaveURL(/\/usage/, { timeout: 15_000 })
      expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
    }
    finally {
      // 复原:验证开关回归缺省(false),避免污染同 run 其他旅程
      await api.patch('/api/v1/admin/settings', { email_verification_enabled: false })
    }
  })
})
