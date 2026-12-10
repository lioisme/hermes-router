import type { Page } from '@playwright/test'
import { expect, test } from '@playwright/test'
import { loginAs, env } from '../fixtures/helpers'

/**
 * STACK_V1 DM-01 / DM-02(暗色模式与 UA 原生面色调)真机判据。
 *
 * 判的是**计算值**,不是代码字面量:
 *  ① 三档各自的 `<html>` 类与 `color-scheme` 等值 —— `color-scheme` 决定 UA **原生控件**
 *     (select 弹层 / 拾色器 / 复选框 / 滚动条 / 校验气泡)画成深色还是浅色。旧形态
 *     只翻 `.dark` 类而 CSS 内 `color-scheme:` 全站 0 处 ⇒ 应用内暗色配白底原生弹层。
 *  ② `system` 档必须**解析成实体类**(官方 `useColorMode` 挂的是 `state` 而非 `store`)
 *     ⇒ `.light` 分支真有主语,不是「只有暗色才有类」的半套形态。
 *  ③ 界面改档 ⇒ 独立单值键 + `<html>` 随动(一条链,零手搓轨道)。
 */
const schemeOf = (page: Page) =>
  page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)
const classOf = (page: Page) =>
  page.evaluate(() => document.documentElement.className)

/** 直接落偏好键再刷新:量的是「应用读到该键时怎么画」,与设置页控件解耦。 */
async function withStoredTheme(page: Page, value: string) {
  await page.evaluate((v) => {
    localStorage.setItem('hermes-router:theme', v)
  }, value)
  await page.reload({ waitUntil: 'domcontentloaded' })
  await expect(page.locator('#app')).toBeVisible()
}

test.describe('f03 主题三态与 UA 面色调 (DM-01/02)', () => {
  test('light / dark 两档:类与 color-scheme 同随', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/settings')
    for (const mode of ['dark', 'light'] as const) {
      await withStoredTheme(page, mode)
      expect(await classOf(page), `${mode} 档未挂对应类`).toContain(mode)
      expect(await schemeOf(page), `${mode} 档 color-scheme 未随动`).toBe(mode)
    }
  })

  test('system 档随 OS 偏好双向解析(不是「只有类名没有色调」)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/settings')
    for (const osScheme of ['dark', 'light'] as const) {
      await page.emulateMedia({ colorScheme: osScheme })
      await withStoredTheme(page, 'auto')
      expect(await classOf(page), `OS=${osScheme} 未解析成实体类`).toContain(osScheme)
      expect(await schemeOf(page), `OS=${osScheme} 的 UA 面色调错档`).toBe(osScheme)
    }
  })

  test('设置页改档 = 存储键与 <html> 类同变(单链路)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/settings')
    // 外观页第一枚 Select = 主题(选项序 light|dark|system,语种无关地取第 2 项 = 深色)
    await page.getByRole('combobox').first().click()
    await page.getByRole('option').nth(1).click()

    await expect
      .poll(() => page.evaluate(() => localStorage.getItem('hermes-router:theme')))
      .toBe('dark')
    await expect(page.locator('html.dark')).toBeAttached()
    expect(await schemeOf(page)).toBe('dark')
  })

  /**
   * DM-05:跨标签页同步。旧形态自持 `ref` + 手写监听 ⇒ 另一页永不随动;
   * 官方轨在**独立单值键**上自带 `storage` 事件监听(`useStorage` 缺省开)——
   * 这也是主题必须从 UI 偏好 JSON 里拆出来的原因(嵌着 ⇒ `e.key` 永不匹配)。
   */
  test('两个标签页:一页改档,另一页不刷新即随动(DM-05)', async ({ page, context }) => {
    await loginAs(page, env.users.user, env.users.password, '/settings')
    const other = await context.newPage()
    await other.goto('/usage', { waitUntil: 'domcontentloaded' })
    await expect(other.locator('#app')).toBeVisible()

    await page.evaluate(() => localStorage.setItem('hermes-router:theme', 'dark'))
    await expect
      .poll(() => other.evaluate(() => document.documentElement.classList.contains('dark')))
      .toBe(true)
    expect(await schemeOf(other)).toBe('dark')
    await other.close()
  })
})
