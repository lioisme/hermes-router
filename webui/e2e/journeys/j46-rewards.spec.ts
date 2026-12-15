import { test, expect } from '@playwright/test'
import { adminApi, adminToken, collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * J46 promotion (2026-12-13): gifts, tasks, activities and gift codes.
 *
 * Admin rows are created through REST (the four-tab dialog tree is covered by
 * vitest); this journey drives the user-visible claim and redeem paths.
 */
test.describe('J46 marketing activities and gift codes', () => {
  test('admin creates a balance activity → user claims it', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const admin = adminApi(page, await adminToken(page))

    const gift = await admin.post('/api/v1/admin/marketing/gifts', {
      kind: 'balance',
      title: 'e2e balance gift',
      amount_micros: 10_000_000,
      valid_days: 0,
    })
    expect(gift.status(), await gift.text()).toBe(200)
    const giftId = (await gift.json()).id as number

    const task = await admin.post('/api/v1/admin/marketing/tasks', {
      kind: 'email_bound',
      params: { verified: false },
      title: 'e2e email task',
    })
    expect(task.status(), await task.text()).toBe(200)
    const taskId = (await task.json()).id as number

    const title = `e2e activity ${Date.now()}`
    const activity = await admin.post('/api/v1/admin/marketing/activities', {
      title,
      description: 'j46',
      gift_ids: [giftId],
      task_ids: [taskId],
      per_user_limit: 1,
      popup: false,
      is_enabled: true,
    })
    expect(activity.status(), await activity.text()).toBe(200)

    await gotoApp(page, '/rewards')
    const card = page.getByTestId('activity-card').filter({ hasText: title })
    // 活动列表 = 真实网关往返;满载矩阵下首屏可慢于默认 8s。
    await expect(card).toBeVisible({ timeout: 20_000 })
    // 2026-12-15 令⑥:任务清单在弹层里,卡内只保留进度。
    await card.getByTestId('activity-tasks-open').click()
    await expect(page.getByTestId('activity-tasks-dialog')).toContainText('邮箱绑定')
    await page.keyboard.press('Escape')
    await card.getByTestId('activity-claim').click()
    // T2(2026-12-15 令②):普通卡片 + 领取后状态位;无翻面动画。
    await expect(card.getByTestId('activity-status')).toContainText('已领取', { timeout: 10_000 })
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('admin creates a gift code batch → user redeems it', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const admin = adminApi(page, await adminToken(page))
    const gift = await admin.post('/api/v1/admin/marketing/gifts', {
      kind: 'balance',
      title: 'e2e code gift',
      amount_micros: 1_000_000,
      valid_days: 0,
    })
    expect(gift.status(), await gift.text()).toBe(200)
    const giftId = (await gift.json()).id as number
    const batch = await admin.post('/api/v1/admin/marketing/codes', {
      gift_ids: [giftId],
      title: 'e2e code batch',
      quantity: 1,
    })
    expect(batch.status(), await batch.text()).toBe(200)
    const codes = (await batch.json()).codes as string[]
    expect(codes).toHaveLength(1)

    await gotoApp(page, '/wallet')
    // 满载矩阵下 actionTimeout(10s) 会先于默认 expect 超时;给输入框显式预算。
    await page.getByTestId('wallet-redeem-input').fill(codes[0], { timeout: 20_000 })
    await page.getByTestId('wallet-redeem-submit').click()
    await expect(page.getByTestId('wallet-redeem-result')).toBeVisible({ timeout: 10_000 })
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
