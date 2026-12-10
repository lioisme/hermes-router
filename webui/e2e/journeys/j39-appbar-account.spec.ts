import { expect, test, type Page } from '@playwright/test'
import { collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * **ZINC_V1 D7 结果级判据**（第八十一次业主令⑦；ADR-ZN-06；AC-30）。
 *
 * 业主所报三件串在一起：
 *  ①「用量趋势菜单选项去掉图标」；
 *  ②「Appbar 菜单按钮去掉图标」；
 *  ③「修复门户、关于页 Appbar 菜单**错位**」。
 *
 * ①② 的静态面由 `scripts/validation/appbar_order.mjs` 四臂守（触发器零图标 ∧ 趋势
 * 选项零图标 ∧ 触发器可见名在位）。本 spec 补的是**结果级**判据 —— 业主肉眼看到的那三件：
 *
 *  **A. 两壳右缘同值**（③ 的根因判据）：错位的真因不是 CSS，是**公共壳的账号位在
 *     已登录态为空**（`AuthShell` 只渲染匿名两口）。空位 ⇒ 账号簇不存在 ⇒ 右缘锚点
 *     落在导航菜单上，而控制台壳的锚点在头像上 ⇒ 两壳右缘差一整个头像宽。改判 = 公共壳
 *     已登录也渲染 `AppbarUser`（同一件，零第二实现）⇒ 四页右缘必须逐像素同值（±1px）。
 *
 *  **B. 匿名两口仍在**（NEPTUNIUM D8 原契约不随 D7 回退）：公共页匿名态 = 登录 + 注册。
 *
 *  **C. 账号菜单触发器可访问名**（② 的结果级面）：原判据对象 `AppNavMenu`
 *     （可见名 + 零前置图标）已随「桌面平铺 + 移动收纳」形态退役 ⇒ 现判账号菜单
 *     图标钮携带非空 `aria-label`（纯图标钮的无障碍名）。
 *     反向负控在静态闸里（加回裸图标即红）；e2e 只判用户在屏上看到的形态。
 *
 * 说明：`/usage` 是 `requiresAuth` 面 —— 匿名访问会被守卫送到 `/login`。故匿名臂的四页
 * 取 `/`、`/about`、`/ecosystem`、`/login`（**认证页也是公共壳**，同样必须两口在位），
 * 并单独断言「匿名访问 `/usage` ⇒ 落到 `/login` 且两口在位」。
 */

/** 已登录臂四页：门户 / 关于 / 图鉴 / 控制台（最后一页 = 右缘基准）。 */
const AUTHED_PAGES = ['/', '/about', '/ecosystem', '/usage'] as const

/** 匿名臂四页（`/login` 是 `/usage` 的匿名落点，同样是公共壳）。 */
const ANON_PAGES = ['/', '/about', '/ecosystem', '/login'] as const

/** 账号簇右缘（px，四舍五入）；缺位 = -1（判据会显形为「两壳差极大」）。 */
async function accountRight(page: Page): Promise<number> {
  return page.evaluate(() => {
    const el = document.querySelector('[data-testid="appbar-user"]') as HTMLElement | null
    if (!el) return -1
    return Math.round(el.getBoundingClientRect().right)
  })
}

test.describe('j39 Appbar 账号位与菜单形态（ZINC_V1 D7；令⑦）', () => {
  test('已登录四页：账号位在位，且右缘与随控制台壳同值（±1px）', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.user, env.users.password, '/usage')
    await expect(page.getByTestId('appbar-user'), '/usage 已登录必须有账号位').toBeVisible()
    const consoleRight = await accountRight(page)
    expect(consoleRight, '控制台壳账号簇右缘必须是有效读数').toBeGreaterThan(0)

    const seen: Array<{ path: string, right: number }> = [{ path: '/usage', right: consoleRight }]
    for (const path of AUTHED_PAGES) {
      if (path === '/usage') continue
      await gotoApp(page, path)
      const marker = page.getByTestId('appbar-user')
      await expect(marker, `${path} 已登录必须有账号位（错位根因 = 该位为空）`).toBeVisible()
      seen.push({ path, right: await accountRight(page) })
    }

    for (const row of seen) {
      expect(
        Math.abs(row.right - consoleRight),
        `${row.path} 账号簇右缘 ${row.right}px 与控制台壳 ${consoleRight}px 不同值（±1px 容差；`
        + '错位回潮 = 公共壳账号位又被拿掉）',
      ).toBeLessThanOrEqual(1)
    }
    expect(errors, `控制台错误：${errors.join(' | ')}`).toEqual([])
  })

  test('匿名四页：账号菜单触发器在位，开菜单后登录/注册两口在位（LANTHANUM D5 菜单化）', async ({ page }) => {
    for (const path of ANON_PAGES) {
      await gotoApp(page, path)
      const trigger = page.getByTestId('appbar-account')
      await expect(trigger, `${path} 匿名缺账号菜单触发器`).toBeVisible()
      await trigger.click()
      await expect(page.getByTestId('appbar-login'), `${path} 匿名缺登录入口`).toBeVisible()
      await expect(page.getByTestId('appbar-register'), `${path} 匿名缺注册入口`).toBeVisible()
      await expect(page.getByTestId('appbar-user'), `${path} 匿名不得出现账号位`).toHaveCount(0)
      await page.keyboard.press('Escape')
    }
  })

  test('匿名访问 /usage ⇒ 落到 /login 且账号菜单两口在位（认证面不吞壳）', async ({ page }) => {
    await gotoApp(page, '/usage')
    await expect(page).toHaveURL(/\/login/, '匿名访问 requiresAuth 面必须落到登录页')
    const trigger = page.getByTestId('appbar-account')
    await expect(trigger).toBeVisible()
    await trigger.click()
    await expect(page.getByTestId('appbar-login')).toBeVisible()
    await expect(page.getByTestId('appbar-register')).toBeVisible()
  })

  test('两壳账号菜单触发器 = 图标钮但有可访问名（令⑦载体改判）', async ({ page }) => {
    // ZINC D7 令⑦ 的原始载体 `AppNavMenu`（可见名 + 零前置图标）已被
    // UNTRISEPTIUM 令⑬ / UNHEXBIUM W6 的「桌面平铺 + 移动收纳」形态取代：
    // 桌面无菜单触发器，移动收纳触发器为折叠指示钮 ⇒ 原判据对象不存在。
    // 保留的可判形态 = 账号菜单触发器（纯图标钮）必须携带可访问名（非空 aria-label）。
    // 两壳账号件不同名：公共壳 `appbar-account`（AuthShell）/ 控制台壳 `appbar-user`（AppbarUser）。
    for (const { path, testId } of [
      { path: '/about', testId: 'appbar-account' },
      { path: '/usage', testId: 'appbar-user' },
    ] as const) {
      if (path === '/usage') await loginAs(page, env.users.user, env.users.password, '/usage')
      else await gotoApp(page, path)
      const trigger = page.getByTestId(testId)
      await expect(trigger, `${path} 缺账号菜单触发器`).toBeVisible()
      expect((await trigger.getAttribute('aria-label') ?? '').trim(), `${path} 图标钮缺可访问名`).not.toBe('')
    }
  })
})
