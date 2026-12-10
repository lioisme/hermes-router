import { test, expect } from '@playwright/test'
import { gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J5 工作台巡览(user)。
 * 断言:侧栏分区渲染;非 admin 业务组仅用户域入口(无管理组);
 * 逐路由可达且零控制台错误;⌘K 命令面板同构可达。
 */
const USER_ROUTES = [
  ['/usage', /用量|Usage/],
  ['/billing', /账单|Billing/],
  ['/wallet', /钱包|Wallet/],
  // RADIUM_V1 D8(令⑥):用户域唯一凭据管理面(实例目录页退役)。
  ['/credentials', /凭据|Credentials/],
  ['/models', /模型|Models/],
  ['/keys', /密钥|Keys/],
  ['/settings', /设置|Settings/],
] as const

test.describe('J5 工作台巡览', () => {
  test('侧栏分区渲染 + 非 admin 无管理组', async ({ page }) => {
    await gotoApp(page, '/usage')
    const nav = page.locator('nav, [data-sidebar], aside').first()
    await expect(nav).toBeVisible()
    // 管理组仅 admin 可见
    await expect(page.getByText('供应商', { exact: false })).toHaveCount(0)
    await expect(page.getByText('全局用量', { exact: false })).toHaveCount(0)
  })

  test('用户域路由逐条可达且零控制台错误', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    for (const [path] of USER_ROUTES) {
      await gotoApp(page, path)
      await expect(page).toHaveURL(new RegExp(path.replace('/', '\\/')))
      // 页面主体渲染(无空白屏)
      await expect(page.locator('#app')).toBeVisible()
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  // 「⌘K 命令面板可唤起」用例随 NEXUS_V1 D10(业主要求⑩:CommandPalette /
  // Appbar 搜索整链退役)作废 —— 面板已不存在,断言它「可唤起」是反向门禁;
  // HORIZON_V1 D13 取证时以「零控制台错误 + 路由可达」为导航面判据(见上一用例)。
})
