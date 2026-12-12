import { expect, test } from '@playwright/test'
import { env, loginAs } from '../fixtures/helpers'

/**
 * 2026-12-12 业主令①⑨:列表骨架统一几何。
 *
 * 判据面 = 有真实 `StackTable` 的管理列表页；把 admin API 压慢后读取
 * `table-panel-skeleton` 的行几何：行体必须 divide-y、行高一致且落在
 * 36px/48px 两档，不允许再出现整块空白骨架或 h-10 手工节奏。
 */
const ROUTES = ['/console/models/platform', '/console/payments']

for (const route of ROUTES) {
  test(`j47 列表骨架几何统一 ${route}`, async ({ page }) => {
    await page.route('**/admin/**', async (intercepted) => {
      await new Promise(r => setTimeout(r, 700))
      await intercepted.continue().catch(() => {})
    })
    await loginAs(page, env.users.admin, env.users.adminPassword, route)

    const panel = page.locator('[data-testid="table-panel-skeleton"]').first()
    await expect(panel, '首帧必须有统一列表骨架').toBeVisible()
    await expect(page.locator('[data-slot="empty"]'), '骨架相位不得同屏空态').toHaveCount(0)

    const rows = panel.locator('.divide-y > *')
    expect(await rows.count(), '骨架必须有多行列表结构').toBeGreaterThan(0)
    const heights = await rows.evaluateAll(nodes =>
      nodes.map((n) => Math.round(n.getBoundingClientRect().height)),
    )
    expect(new Set(heights).size, `行高必须一致: ${heights.join(',')}`).toBe(1)
    const h = heights[0]!
    expect(h === 36 || h === 48, `行高必须是 36/48px 两档,实得 ${h}`).toBe(true)

    await page.unroute('**/admin/**')
    await expect(panel, '终态骨架必须退场').toHaveCount(0, { timeout: 20_000 })
  })
}
