import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, gotoApp } from '../fixtures/helpers'

/**
 * WO-111 G12(令⑳):复制按钮明文 HTTP 兜底轨**真浏览器**回归。
 *
 * 根因结论(何层失效):生产 = 明文 HTTP ⇒ `navigator.clipboard` 恒 undefined,
 * 复制恒走 `legacyCopy` 兜底;该兜底此前缺 `focus()`(非聚焦元素在 Firefox/WebKit
 * 与对话框焦点受限场景下 select() 不入文档选区 ⇒ execCommand 复制空/false),且
 * textarea 恒挂 body、焦点陷阱把焦点拉回对话框 ⇒ selection 丢失。修复形态 =
 * focus + 挂进当前 `[role="dialog"]` 容器 + 焦点还原(copy.ts)。
 *
 * 为何单测未覆盖:copy.spec 纯 mock execCommand(jsdom 无 selection/focus/user
 * activation 语义);既有 e2e 绑 127.0.0.1 = 安全上下文恒走主路径(j26/d02 还
 * grantPermissions)⇒ 兜底轨在真浏览器零执行零验证。
 *
 * 手法 = j40 同款 addInitScript:页面脚本执行前删 `navigator.clipboard`(模拟
 * 明文 HTTP 非安全上下文),并包 execCommand 探针证明兜底轨真被走到。
 * 判据:兜底轨成功反馈(「已复制」吐司)+ 零失败吐司 + 零控制台错误。
 */
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    try {
      delete Navigator.prototype.clipboard
    }
    catch {
      // 旧运行时无可删属性时保持原样
    }
    try {
      Object.defineProperty(Navigator.prototype, 'clipboard', {
        configurable: true,
        value: undefined,
      })
    }
    catch {
      // 同上:以 undefined 覆盖失败则该环境本就非安全上下文形态
    }
    ;(window as unknown as { __execCopyInvoked?: boolean }).__execCopyInvoked = false
    const orig = typeof document.execCommand === 'function'
      ? document.execCommand.bind(document)
      : null
    document.execCommand = ((cmd: string, ...rest: unknown[]) => {
      if (cmd === 'copy')
        (window as unknown as { __execCopyInvoked?: boolean }).__execCopyInvoked = true
      return orig ? Reflect.apply(orig, document, [cmd, ...rest]) as boolean : false
    }) as typeof document.execCommand
  })
})

test('明文 HTTP:复制走兜底轨且成功反馈,零失败吐司', async ({ page }) => {
  const errors = collectConsoleErrors(page)
  // 本人视图身份卡 UUID 复制钮(user 态;aria-label = t('userProfile.userId'))
  await gotoApp(page, `/user/${env.ids.alice}`)
  const copyBtn = page.getByRole('button', { name: 'UUID' })
  await expect(copyBtn).toBeVisible()
  await copyBtn.click()
  // 成功反馈 = `common.copied`(zh-CN「已复制」);失败轨「复制失败」零出现
  await expect(page.getByText('已复制', { exact: true })).toBeVisible()
  await expect(page.getByText(/复制失败/)).toHaveCount(0)
  expect(
    await page.evaluate(
      () => (window as unknown as { __execCopyInvoked?: boolean }).__execCopyInvoked,
    ),
    '兜底轨(execCommand)必须真被走到',
  ).toBe(true)
  expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
})
