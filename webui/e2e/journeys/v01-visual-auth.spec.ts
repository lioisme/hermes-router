import { test, expect, type Page } from '@playwright/test'
import { gotoApp } from '../fixtures/helpers'

/**
 * T9 §4 视觉基线 —— 确定性页面像素比对(桌面 1440×900 / 移动 375×812 两 project)。
 *
 * 仅覆盖**零后端数据**的匿名页(登录/注册/忘记密码):e2e 每次全新临时库,
 * 数据页的时间戳/金额/ID 逐轮变化,像素基线不可提交复现 —— 数据页的健康度
 * 由 v02 的布局/无障碍/零报错断言承担(非像素 diff)。
 *
 * 快照命名随 `{projectName}` 分列(visual-desktop / visual-mobile),互不覆盖。
 * 首录用 `--update-snapshots` 生成基线并入库;此后为回归门禁。
 */
async function settle(page: Page) {
  await page.evaluate(() => document.fonts?.ready)
  await page.waitForLoadState('networkidle')
  await page.waitForTimeout(250)
}

test.describe('V1 认证页视觉基线', () => {
  test('登录页', async ({ page }) => {
    await gotoApp(page, '/login')
    await settle(page)
    await expect(page).toHaveScreenshot('login.png', { animations: 'disabled', maxDiffPixelRatio: 0.01 })
  })

  test('注册页', async ({ page }) => {
    await gotoApp(page, '/register')
    await settle(page)
    await expect(page).toHaveScreenshot('register.png', { animations: 'disabled', maxDiffPixelRatio: 0.01 })
  })

  test('忘记密码页(步骤①)', async ({ page }) => {
    await gotoApp(page, '/forgot-password')
    await settle(page)
    await expect(page).toHaveScreenshot('forgot.png', { animations: 'disabled', maxDiffPixelRatio: 0.01 })
  })

  /**
   * MOLYBDENUM_V1 D1(业主要求⑥):「记住我」行零染色 —— 计算值判据。
   *
   * 为什么不靠上面的像素基线:染色是 `color-mix(oklab, var(--primary) 5%)` 级
   * (暗档 10%),低于 Playwright 缺省像素阈值 ⇒ **结构性不可见**(该缺陷曾因此
   * 穿过 v01 基线)。唯一能失败的判据 = 直读计算值:FieldLabel 的
   * `has-data-[state=checked]:bg-primary/5` 只在控件被**包裹**时命中,
   * 兄弟关系(正解)恒透明。
   */
  test('登录页记忆行零染色(浅/暗两档计算值)', async ({ page }) => {
    await gotoApp(page, '/login')
    await settle(page)
    const read = () => page.evaluate(() => {
      const label = document.querySelector('label[for="login-remember"]')
      const cb = document.querySelector('#login-remember')
      return {
        bg: label ? getComputedStyle(label).backgroundColor : null,
        checked: cb?.getAttribute('data-state') === 'checked',
        sibling: cb?.parentElement?.getAttribute('data-slot') === 'field',
      }
    })
    const light = await read()
    expect(light.checked, '记忆行默认勾选(夹具前提)').toBe(true)
    expect(light.sibling, '控件与 FieldLabel 为兄弟关系').toBe(true)
    expect(light.bg).toBe('rgba(0, 0, 0, 0)')
    await page.evaluate(() => document.documentElement.classList.add('dark'))
    await page.waitForTimeout(100)
    const dark = await read()
    expect(dark.bg).toBe('rgba(0, 0, 0, 0)')
  })

  /** MOLYBDENUM_V1 D2(业主要求⑥):auth 页密码框加载即掩码 —— 浏览器密码管理器契约。 */
  test('登录页密码框加载即 type=password', async ({ page }) => {
    await gotoApp(page, '/login')
    const pw = page.locator('input#login-password')
    await expect(pw).toHaveAttribute('type', 'password')
    await expect(pw).toHaveAttribute('autocomplete', 'current-password')
  })
})
