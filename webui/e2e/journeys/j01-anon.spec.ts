import { test, expect } from '@playwright/test'
import { gotoApp, publicConfig, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J1 未登录可见面(anon)。
 * 断言:登录页品牌随 /public/config;OAuth 按钮遍历 providers;注册入口可达;
 * 未登录访问受保护路由被守卫重定向到登录页并保留 next。
 */
test.describe('J1 未登录可见面', () => {
  test('登录页品牌与开关随 /public/config', async ({ page }) => {
    const cfg = await publicConfig(page)
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/login')
    // 品牌名直出(来自 public config,零硬编码)
    await expect(page.getByText(String(cfg.brand_name), { exact: false }).first()).toBeVisible()
    // 登录表单要素齐备
    await expect(page.locator('input').first()).toBeVisible()
    await expect(page.getByRole('button', { name: /登录/ }).first()).toBeVisible()
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('OAuth 按钮遍历 providers(登录态可用提供方)', async ({ page }) => {
    const cfg = await publicConfig(page)
    await gotoApp(page, '/login')
    const providers = (cfg.oauth?.providers ?? []) as Array<{ id: string; display_name: string }>
    for (const p of providers) {
      // 提供方按钮以 display_name 呈现(未配置凭据的提供方由后端不下发)
      await expect(page.getByText(p.display_name, { exact: false }).first()).toBeVisible()
    }
  })

  test('注册入口可达(registration_enabled 时)', async ({ page }) => {
    const cfg = await publicConfig(page)
    test.skip(cfg.registration_enabled === false, 'registration_enabled=false:注册入口应隐藏')
    await gotoApp(page, '/login')
    const toRegister = page.getByText(/注册/, { exact: false }).first()
    await expect(toRegister).toBeVisible()
    await toRegister.click()
    await expect(page).toHaveURL(/\/register/)
  })

  test('未登录访问受保护路由 → 重定向登录并保留 next', async ({ page }) => {
    await gotoApp(page, '/usage')
    await expect(page).toHaveURL(/\/login/)
    expect(page.url()).toContain('next=')
  })
})
