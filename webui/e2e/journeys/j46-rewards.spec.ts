import { test, expect } from '@playwright/test'
import { adminToken, collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * J46 奖励中心(WO-162 令①③)。
 *
 * 判据(结果级):
 *  ① 管理面可经 API 建立额度卡与绑定类任务(六类之一);
 *  ② `/console/marketing` 台账出现该任务(code 可见);
 *  ③ `/rewards` 用户面出现该任务(管理员自定义标题可见)与额度值;
 *  ④ 控制台零错误。
 *
 * 领取/发卡/计费链路 = Rust 集成测试(`tests/rewards.rs`)+ 领域单测覆盖;
 * 本旅程只钉「两端界面与端点真的连通」。
 */
test.describe('J46 奖励中心', () => {
  test('管理员建卡与任务 → 用户面可见', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const uniq = `${Date.now()}`
    const auth = { Authorization: `Bearer ${token}` }

    const itemRes = await page.request.post('/api/v1/admin/marketing/items', {
      headers: auth,
      data: {
        code: `e2e-card-${uniq}`,
        title: `E2E卡-${uniq}`,
        tokens: 1000,
        valid_days: 30,
        model_ids: [env.vms.chat],
      },
    })
    expect(itemRes.ok(), await itemRes.text()).toBeTruthy()
    const itemId = (await itemRes.json()).item.id as number

    // WO-166 令③:条件统一归门槛;任务只引用 gate_ids。
    const gateRes = await page.request.post('/api/v1/admin/marketing/gates', {
      headers: auth,
      data: {
        title: `E2E门槛-${uniq}`,
        description: `E2E门槛说明-${uniq}`,
        kind: 'token_usage',
        params: { tokens: 10 },
      },
    })
    expect(gateRes.ok(), await gateRes.text()).toBeTruthy()
    const gateId = (await gateRes.json()).gate.id as number

    const taskRes = await page.request.post('/api/v1/admin/marketing/tasks', {
      headers: auth,
      data: {
        gate_ids: [gateId],
        title: `E2E任务-${uniq}`,
        description: `E2E说明-${uniq}`,
        item_ids: [itemId],
      },
    })
    expect(taskRes.ok(), await taskRes.text()).toBeTruthy()
    const taskId = (await taskRes.json()).task.id as number
    // W3:编号服务端派生(响应只回 id)⇒ 拉管理列表取派生 code 作台账锚点。
    const listRes = await page.request.get('/api/v1/admin/marketing/tasks?page=1&page_size=100', { headers: auth })
    expect(listRes.ok(), await listRes.text()).toBeTruthy()
    const taskCode = ((await listRes.json()).data as Array<{ id: number, code: string }>)
      .find(t => t.id === taskId)?.code
    expect(taskCode, '派生编号必须在台账可见').toBeTruthy()

    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/marketing')
    await expect(page.getByText(taskCode!)).toBeVisible({ timeout: 10_000 })

    await loginAs(page, env.users.admin, env.users.adminPassword, '/rewards')
    await expect(page.getByText(`E2E任务-${uniq}`)).toBeVisible({ timeout: 10_000 })
    await expect(page.getByText(/1,000|1000/).first()).toBeVisible()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  /**
   * WO-165 令⑨:投放直接领取 + 左下角悬浮卡。
   * 判据:管理员建投放 → 用户控制台左下角出现整卡 → 点击领取 → 卡消失(已领)。
   */
  test('管理员建投放 → 用户左下角悬浮卡点击领取', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const uniq = `${Date.now()}`
    const auth = { Authorization: `Bearer ${token}` }

    const itemRes = await page.request.post('/api/v1/admin/marketing/items', {
      headers: auth,
      data: {
        title: `E2E投放卡-${uniq}`,
        tokens: 100,
        valid_days: 7,
        model_ids: [env.vms.chat],
      },
    })
    expect(itemRes.ok(), await itemRes.text()).toBeTruthy()
    const itemId = (await itemRes.json()).item.id as number

    const dropRes = await page.request.post('/api/v1/admin/marketing/drops', {
      headers: auth,
      data: { title: `E2E投放-${uniq}`, item_ids: [itemId], gate_ids: [] },
    })
    expect(dropRes.ok(), await dropRes.text()).toBeTruthy()

    await loginAs(page, env.users.user, env.users.password, '/usage')
    const dock = page.getByTestId('reward-drop-dock')
    await expect(dock).toBeVisible({ timeout: 10_000 })
    await dock.click()
    await expect(dock).toHaveCount(0, { timeout: 10_000 })
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
