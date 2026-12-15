import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * AMERICIUM_V1 D9(第九十二次业主令⑧):明文 HTTP 下凭证提交不得再出
 * 「页面出现异常,请刷新后重试」。
 *
 * 复现方式 = 在页面脚本执行前删除 `Crypto.prototype.randomUUID`(非安全上下文
 * 的真实形态)。旧实现 `crypto.randomUUID()` 直接抛 TypeError ⇒ 全局 errorHandler
 * 渲染 clientError;新实现走 `newIdempotencyKey()` 的 `getRandomValues` 兜底。
 *
 * 判据:对话框关闭 + 列表出现该凭证 + 页面零「页面出现异常」+ 零控制台错误。
 */
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    // 模拟明文 HTTP(非安全上下文):randomUUID 不存在,getRandomValues 仍在
    try {
      Object.defineProperty(Crypto.prototype, 'randomUUID', {
        configurable: true,
        value: undefined,
      })
    }
    catch {
      // 旧运行时无可删属性时保持原样;本用例在该环境无意义
    }
  })
})

test('明文 HTTP:凭证 UI 提交成功,零 clientError', async ({ page }) => {
  const errors = collectConsoleErrors(page)
  const label = `e2e-insecure-${Date.now()}`
  await loginAs(page, env.users.user, env.users.password, '/credentials')
  await expect(page).toHaveURL(/\/credentials$/)
  await page.getByTestId('credential-add').click()
  // 2026-12-15 令⑤:添加凭证 = 独立创建页,不再是对话框。
  await expect(page).toHaveURL(/\/credentials\/new/)
  await page.locator('#pc-label').fill(label)
  const key = page.locator('#pc-key')
  await expect(key, 'fixture 实例必须支持粘贴凭证').toBeVisible()
  await key.fill(`sk-insecure-${Date.now()}`)
  await page.getByTestId('credential-submit').click()
  await expect(page).toHaveURL(/\/credentials$/)
  await expect(page.getByText(label)).toBeVisible()
  await expect(page.getByText(/页面出现异常|Something went wrong on this page/)).toHaveCount(0)
  expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
})
