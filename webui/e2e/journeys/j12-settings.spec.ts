import { test, expect } from '@playwright/test'
import { adminToken, adminApi, loginAs, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J12 个人资料·改密(user)。
 * 断言:资料页改密弹层(旧密码 + 两遍新密码)→ 保存成功即 token_version
 * bump 全端登出 → 回登录页。
 * 纪律:专用账号 j12user(改密污染会话,token 全端失效),try/finally 清理。
 * CLARITY_V1 D6(业主要求⑤):入口自设置页 security Tab 迁入 `/user/:id`;
 * 弹层内 `settings-*-submit` 标识保留(历史契约锚,非归属声明)。
 */
test.describe('J12 个人资料·改密', () => {
  test('改密成功 → token_version bump → 回登录页', async ({ page }) => {
    // 建户 + 登录 + 改密(30s 跳转判据)+ finally 删户;满载时 45s 不够清理。
    test.setTimeout(90_000)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const create = await api.post('/api/v1/admin/users', {
      username: 'j12user', password: 'User#12345', email: 'j12@example.com', email_verified: true,
    })
    expect(create.status(), `建户: ${create.status()}`).toBe(201)
    const uid = (await create.json()).user.id

    const errors = collectConsoleErrors(page)
    try {
      await loginAs(page, 'j12user', 'User#12345', `/user/${uid}`)
      // CLARITY_V1 D6(要求⑤):改密入口自「设置 → 安全 Tab」迁入本人资料页 ⇒ 无 Tab 一步
      await page.getByTestId('profile-edit-password').click()
      await page.locator('#set-pw-old').fill('User#12345')
      await page.locator('#set-pw-new').fill('User#23456')
      await page.locator('#set-pw-confirm').fill('User#23456')
      await page.getByTestId('settings-password-submit').click()

      await expect(page).toHaveURL(/\/login/, { timeout: 30_000 })
      expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
    }
    finally {
      await api.delete(`/api/v1/admin/users/${uid}`)
    }
  })
})
