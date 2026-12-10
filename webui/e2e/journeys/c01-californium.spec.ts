import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * CALIFORNIUM_V1 D1/D2/D3 验收聚焦族（第九十五次业主令）:
 *  ① 部署角色呈现(CF-02 → FERMIUM_V1 令①改判):standalone 腿横幅与侧栏 Beta
 *     徽标双双零渲染(staging/test-replica 注入 = 单测面钉死);
 *  ② 三面横向导航(CF-07 → FERMIUM_V1 令⑤改判):config ⇄ models ⇄ credentials
 *     页头互达(当前面自隐);
 *  ③ 实例模型弹层零参数(NOBELIUM D3 改判):只剩 wire 锚 + 启停,展示名/上下文零残留;
 *  ④ 获取模型列表改名(CF-08):按钮/弹层标题 = 新词面,零旧「从上游获取」;
 *  ⑤ 零控制台错误。
 */
const PROVIDER_ID = env.instances.a

test.describe('CALIFORNIUM 实例三能力与呈现', () => {
  test('部署角色呈现:standalone 腿零横幅零 Beta 徽标', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    await expect(page.locator('[data-testid="deployment-role-banner"]')).toHaveCount(0)
    await expect(page.locator('[data-testid="beta-badge"]')).toHaveCount(0)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('三面独立可达:列表「更多」菜单为入口单源(FERMIUM_V1 令⑤改判)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    // FERMIUM_V1 D4:页头 ProviderSurfaceNav 退役 ⇒ 页面零跨面入口按钮
    await gotoApp(page, `/console/providers/${PROVIDER_ID}/config`)
    await expect(page.locator('[data-testid^="surface-nav-"]')).toHaveCount(0)
    await gotoApp(page, `/console/providers/${PROVIDER_ID}/models`)
    await expect(page.locator('[data-testid^="surface-nav-"]')).toHaveCount(0)
    await gotoApp(page, `/console/providers/${PROVIDER_ID}/credentials`)
    await expect(page.locator('[data-testid^="surface-nav-"]')).toHaveCount(0)
    // 三面经列表卡片「更多」菜单直达(编辑/模型管理/凭证管理)
    const openMenu = async () => {
      await gotoApp(page, '/console/providers')
      await page.locator(`[data-testid="provider-more-${PROVIDER_ID}"]`).first().click()
    }
    await openMenu()
    await page.locator('[data-action="edit"]').click()
    await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/config$`))
    await openMenu()
    await page.locator('[data-action="models"]').click()
    await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/models$`))
    await openMenu()
    await page.locator('[data-action="credentials"]').click()
    await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/credentials$`))
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('实例模型弹层:零参数(wire 锚 + 启停)+ 「获取模型列表」新词面', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    await gotoApp(page, `/console/providers/${PROVIDER_ID}/models`)
    // CF-08 改名:旧词零残留,新词在位(按钮 = 获取模型列表)
    await expect(page.locator('#main-content')).not.toContainText('从上游获取')
    await expect(page.locator('#main-content')).toContainText('获取模型列表')
    // NOBELIUM D3(第九十九次业主令②):上游模型零参数 —— 弹层只剩 wire 锚 + 启停;
    // 展示名/上下文编辑位退役(迁移 131),零残留断言。
    await page.getByRole('button', { name: '添加模型' }).click()
    await expect(page.locator('#up-vendor')).toBeVisible()
    await expect(page.locator('#up-display')).toHaveCount(0)
    await expect(page.locator('#up-context')).toHaveCount(0)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
