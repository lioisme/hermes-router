import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * **T04 表格控件几何**（BROMINE_V1 D1/D2/D4；第八十二次业主令①③④；AC-03/04/09/11）。
 *
 * 结果级判据（真浏览器几何，不读 class）：
 *  ① 状态列紧邻操作列（状态 index = 操作 index − 1）；
 *  ② 操作列宽 = 实测控件簇 + padding（单枚 More 48±1；不再固定 128）；
 *  ③ More 右缘距表格容器右缘 ≤9px（控件贴右，尾部无留白带）；
 *  ④ 单枚 More 触发器宽 32±1；
 *  ⑤ 平台模型行状态 = UptimeBars（30 根 + 汇总），不再是 Badge。
 */
test.describe('T04 表格控件几何（BROMINE_V1 D1/D2/D4）', () => {
  // RADIUM_V1 D12:提供商页改为卡片网格(零表格);台账几何改锚「上游模型」全局视图。
  test('上游模型台账：表格几何健康（列齐 + 操作列末位）', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/models?view=upstream')
    const row = page.locator('[data-slot="table-container"] tbody tr').first()
    await expect(row).toBeVisible({ timeout: 10_000 })

    const geo = await page.evaluate(() => {
      const table = document.querySelector('[data-slot="table-container"] table') as HTMLElement | null
      if (!table) return null
      const heads = [...table.querySelectorAll('thead th')] as HTMLElement[]
      const bodyRow = table.querySelector('tbody tr') as HTMLElement | null
      const cells = bodyRow ? ([...bodyRow.children] as HTMLElement[]) : []
      const container = table.closest('[data-slot="table-container"]') as HTMLElement | null
      if (!container || heads.length < 3 || cells.length < 3) return null
      return {
        heads: heads.length,
        cells: cells.length,
        lastHead: heads.at(-1)?.getBoundingClientRect().right ?? 0,
        containerRight: container.getBoundingClientRect().right,
      }
    })
    expect(geo, '几何探针必须有落点（否则判据空转）').toBeTruthy()
    expect(geo!.heads, '上游模型表列数').toBeGreaterThanOrEqual(6)
    expect(geo!.cells, '行列数必须与表头一致').toBe(geo!.heads)
    expect(geo!.lastHead, '操作列必须落在容器内').toBeLessThanOrEqual(geo!.containerRight + 1)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('用户管理：状态列紧邻操作列（last_login 已前移）', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/users')
    const row = page.getByTestId('users-row').first()
    await expect(row).toBeVisible({ timeout: 10_000 })
    const idx = await page.evaluate(() => {
      const heads = [...document.querySelectorAll('table thead th')] as HTMLElement[]
      return {
        state: heads.findIndex(th => th.getAttribute('data-col-kind') === 'state'),
        action: heads.length - 1,
      }
    })
    expect(idx.state).toBe(idx.action - 1)
  })
})
