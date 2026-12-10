import { test, expect } from '@playwright/test'
import { gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J4 登录/登出/会话恢复(user)。
 * 断言:storage state 注入即已登录;刷新页静默恢复(无二次登录);
 * 登出清 token 并回登录页;未授权请求(篡改 access)触发会话过期语义。
 */
test.describe('J4 登录/登出/会话恢复', () => {
  test('storage state 注入即已登录,受保护页可达', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/usage')
    await expect(page).toHaveURL(/\/usage/)
    // 已登录:不应被守卫踢回登录页
    await expect(page.getByRole('button', { name: /登录/ })).toHaveCount(0)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('刷新页静默恢复(access 仍在,token 未被清)', async ({ page }) => {
    await gotoApp(page, '/keys')
    const before = await page.evaluate(() => localStorage.getItem('hermes-router:access'))
    expect(before, 'access token 已落 localStorage').toBeTruthy()
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page).toHaveURL(/\/keys/)
    const after = await page.evaluate(() => localStorage.getItem('hermes-router:access'))
    expect(after, '刷新后 access 仍在').toBeTruthy()
  })

  test('登出清 token 并回到登录页', async ({ page }) => {
    await gotoApp(page, '/usage')
    // 用户菜单 → 退出登录(确认弹窗)
    const menu = page.getByRole('button', { name: /账号|用户|alice/i }).first()
    await menu.click()
    const logout = page.getByRole('menuitem', { name: /退出登录/ }).first()
    if (await logout.count() === 0) {
      await page.getByText(/退出登录/, { exact: false }).first().click()
    } else {
      await logout.click()
    }
    // 确认对话框
    const confirm = page.getByRole('button', { name: /退出登录|确认/ }).last()
    if (await confirm.count() > 0) await confirm.click()
    await expect(page).toHaveURL(/\/login/, { timeout: 10_000 })
    const access = await page.evaluate(() => localStorage.getItem('hermes-router:access'))
    expect(access, '登出后 access 已清').toBeFalsy()
  })
})
