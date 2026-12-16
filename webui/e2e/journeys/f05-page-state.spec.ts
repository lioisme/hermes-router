import { expect, test } from '@playwright/test'
import { collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * PALLADIUM_V1 D6(业主要求⑤:「前端界面要求不需要负责每个页面的状态」)的真机判据。
 *
 * 业主给的正是这条可自动化形状:用量总览滚到底 → 去别的页 → 回来,**应是全新状态**。
 * 旧形态在框架层(`AppShell.vue`)自持一份「路径 → scrollTop」记账,回来即回原位。
 *
 * 导航一律走 `goBack()`(history POP ⇒ vue-router 站内换页,**不重载文档**):
 * 用 `page.goto()` 会真重载,滚动位置天然是 0,判据就只是在测浏览器(空转)。
 */
test.describe('F05 页面零状态', () => {
  test('换页回顶:滚到底 → 离开 → 回来 = 全新', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/usage')
    const host = page.locator('#app-scroll')

    // 量程自证:先证明这页真能滚到底(否则「回到 0」对不可滚的页面恒真)
    await host.evaluate(el => el.scrollTo(0, el.scrollHeight))
    const bottom = await host.evaluate(el => el.scrollTop)
    expect(bottom, '页面不可滚 ⇒ 本判据失去载体').toBeGreaterThan(200)

    await gotoApp(page, '/billing')
    await page.goBack()
    await page.waitForURL(/\/usage$/)

    await expect
      .poll(() => host.evaluate(el => el.scrollTop), '换页回来不得保留旧位移(业主要求⑤)')
      .toBe(0)
    expect(
      await page.evaluate(() => document.documentElement.scrollTop + document.body.scrollTop),
      '文档恒不当滚动宿主(V50)',
    ).toBe(0)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('确认框属发起页:换页即归零,不留幽灵弹层', async ({ page }) => {
    await gotoApp(page, '/usage')
    await gotoApp(page, '/keys')

    await page.getByTestId('keys-create').click()
    await page.locator('#key-name').fill('f05-ghost')
    await page.getByTestId('keys-create-submit').click()
    const plain = page.getByRole('dialog').filter({ hasText: '密钥已创建' })
    await expect(plain, '建钥回执弹层(满载时创建请求可慢于默认 8s)').toBeVisible({ timeout: 20_000 })
    await plain.getByTestId('key-plaintext-close').click()

    // 窄档渲染移动卡片（行不在 table 里）：按行内文本定位卡片并点其触发器。
    const keyRow = page.locator('tr, [data-testid^="key-mobile-"]').filter({ hasText: 'f05-ghost' }).first()
    await keyRow.locator('[data-testid="row-more"], [aria-label="更多操作"]').first().click()
    await page.getByRole('menuitem', { name: '删除' }).click()
    const confirm = page.getByRole('alertdialog')
    await expect(confirm, '删除确认框应已浮现').toBeVisible()

    // 站内换页(不重载文档)⇒ 属于上一页的确认框必须归还
    await page.goBack()
    await expect(
      page.getByRole('alertdialog'),
      '换页后不得残留别页发起的确认框(模块级 confirmState 跨页驻留)',
    ).toHaveCount(0)
  })
})
