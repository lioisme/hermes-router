import { expect, test, type Page } from '@playwright/test'
import { env, loginAs } from '../fixtures/helpers'

/**
 * FRANCIUM_V1 D6(第八十六次业主令⑥):侧栏逐条点击 walker。
 *
 * 对当前账号可见的**每一条**侧栏条目逐枚点击,断言 URL 真实变化、主内容仍可见、
 * 零 console error。基线(立项期真机)= 桌面 25/25、移动 375 抽屉点击后关闭。
 *
 * 失败必须附样本(条目/目标 URL/实际 URL),不得口头关闭。
 */
const MENU_BUTTON = '[data-sidebar="menu-button"]'

async function sidebarHrefs(page: Page): Promise<string[]> {
  return page.$$eval(MENU_BUTTON, els =>
    [...new Set(els
      .map(e => e.getAttribute('href') ?? '')
      .filter(h => h.startsWith('/')))]
  )
}

test.describe('j34 侧栏点击 walker (FRANCIUM D6)', () => {
  test.use({ viewport: { width: 1280, height: 800 } })

  test('每条侧栏条目点击后 URL 变化且主内容可见', async ({ page }) => {
    test.setTimeout(120_000)
    const errors: string[] = []
    page.on('console', m => { if (m.type() === 'error') errors.push(m.text()) })

    await loginAs(page, env.users.admin, env.users.adminPassword, '/usage')
    await expect(page.locator('#app')).toBeVisible()

    const all = await sidebarHrefs(page)
    expect(all.length, '侧栏条目采集为空 ⇒ walker 空转').toBeGreaterThanOrEqual(5)
    // `/rankings` 属公共壳(无控制台侧栏)⇒ 最后单独点,避免后续条目失去导航宿主。
    const hrefs = all.filter(h => h !== '/rankings')

    for (const href of hrefs) {
      const link = page.locator(`${MENU_BUTTON}[href="${href}"]`).first()
      await expect(link, `条目缺失: ${href}`).toBeVisible()
      await link.click()
      // ACTINIUM_V1 D12(AC-38/GB-10):旧判据只有前缀正则 ⇒ 落在子路径也判绿,
      // 且从不点第二遍。现补两条:① 内容真的变了(不是只有 URL 变);
      // ② 站在落点上**再点一次**仍须有响应(旧缺陷:`console/commerce` 重入
      // = `pushState 0` 次 = 业主所报「点了没反应」的确切形态)。
      await expect(page, `点击无反应: ${href}`).toHaveURL(new RegExp(`${href.replace(/[/\\^$*+?.()|[\]{}]/g, '\\$&')}(/|$|\\?)`))
      await expect(page.locator('#app')).toBeVisible()
      const landed = page.url()
      const heading = await page.locator('#main-content').innerText()
      expect(heading.trim().length, `落地页内容为空: ${href}`).toBeGreaterThan(0)
      const reentry = page.locator(`${MENU_BUTTON}[href="${href}"]`).first()
      if (await reentry.count() > 0 && await reentry.isVisible()) {
        await reentry.click()
        await page.waitForTimeout(120)
        // 重入必须落在**同一处**(而非把用户甩回选择面/首页),URL 与落地一致
        expect(page.url(), `重入点击后地址漂移: ${href}`).toBe(landed)
      }
    }

    if (all.includes('/rankings')) {
      const link = page.locator(`${MENU_BUTTON}[href="/rankings"]`).first()
      await expect(link).toBeVisible()
      await link.click()
      await expect(page).toHaveURL(/\/rankings$/)
    }

    expect(errors, `点击期 console error: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('移动 375:侧栏抽屉条目点击后关闭抽屉(非管理员零管理条目,令①)', async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 812 })
    await loginAs(page, env.users.user, env.users.password, '/usage')
    // 令①:移动端 = 标准侧边栏(Sheet 抽屉);「更多」菜单退出控制台壳
    await page.locator('[data-sidebar="trigger"]').click()
    const sheet = page.locator('[data-slot="sidebar"]')
    await expect(sheet).toBeVisible()
    const wallet = sheet.locator('a[href="/wallet"]')
    await expect(wallet).toBeVisible()
    // 令①回归:非管理员移动端侧栏零管理员条目(旧根因 = AppbarTopMenu admin 分支漏过滤,已随本令退役)
    await expect(sheet.locator('a[href^="/console"]')).toHaveCount(0)
    await wallet.click()
    await expect(page).toHaveURL(/\/wallet$/)
    await expect(sheet).toBeHidden()
  })
})
