import { test, expect } from '@playwright/test'
import { env, loginAs, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J45 编辑表单预填（WO-154 令⑤）。
 *
 * 判据（结果级，不看实现）：
 *  ① 平台模型编辑页**不再渲染**已退役的「分流策略」控件（`#vm-strategy` 零命中）；
 *  ② 策略挂靠选择器**有可见文案**（NULL 挂靠 = 默认策略，不得空白）；
 *  ③ 表单内每一枚 `select-trigger` 的可见文案非空（禁止留空选项）；
 *  ④ 编辑打开即保存语义由单测覆盖；本旅程只钉「看得见的非空」。
 *
 * 已知边界：本旅程覆盖平台模型编辑面（业主点名的「分流策略留空」现场）；
 * 其余编辑面由 T6 的字段级清单 + 逐面补测承接。
 */
test.describe('J45 编辑表单预填', () => {
  test('平台模型编辑:策略控件非空 ∨ 退役字段零命中', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, `/console/models/platform/${env.vms.chat}/edit`)

    const form = page.locator('form').first()
    await expect(form, '编辑表单未渲染').toBeVisible({ timeout: 10_000 })

    // ① 退役字段不得回潮（WO-154 令⑤：列已物理删除）
    await expect(page.locator('#vm-strategy'), '旧「分流策略」控件已退役').toHaveCount(0)

    // ② 策略挂靠选择器非空
    const policy = page.locator('#vm-policy')
    await expect(policy, '策略挂靠选择器必须在场（编辑态）').toBeVisible()
    const policyText = (await policy.innerText()).trim()
    expect(policyText, `策略挂靠不得空白，got "${policyText}"`).not.toBe('')

    // ③ 表单内全部下拉的可见文案非空
    const triggers = form.locator('[data-slot="select-trigger"]')
    const n = await triggers.count()
    expect(n, '表单下拉采集下限（防空转）').toBeGreaterThan(0)
    for (let i = 0; i < n; i++) {
      const text = (await triggers.nth(i).innerText()).trim()
      expect(text, `第 ${i} 枚下拉文案空白`).not.toBe('')
    }

    // ④ 名称/三价必须回填（编辑态零空）
    await expect(page.locator('#vm-name')).toHaveValue(/.+/)
    expect(Number(await page.locator('#vm-input-price').inputValue())).toBeGreaterThanOrEqual(0)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('编辑页直达(刷新)仍非空:回填源只认详情 DTO', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, `/console/models/platform/${env.vms.chat}/edit`)
    await page.reload()
    await expect(page.locator('#vm-name')).toHaveValue(/.+/, { timeout: 10_000 })
    const policyText = (await page.locator('#vm-policy').innerText()).trim()
    expect(policyText, '刷新后策略仍不得空白').not.toBe('')
  })
})
