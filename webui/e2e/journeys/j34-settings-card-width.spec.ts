import { expect, test } from '@playwright/test'
import { gotoApp } from '../fixtures/helpers'

/**
 * 业主 2026-12-12：系统设置同界面板块横向尺寸一致；社群群组独立成卡。
 *
 * 判据 = 真浏览器里同分区所有 `[data-slot="card"]` 的左右边界一致（±1px）。
 * `/console/settings/api` 是历史混宽最明显的分区（服务地址 896 + 其它 672）。
 */
test('系统设置同分区卡片横向尺寸一致', async ({ page }) => {
  await gotoApp(page, '/console/settings/api')
  await page.waitForLoadState('load')
  await page.waitForTimeout(400)

  const boxes = await page.evaluate(() => {
    return [...document.querySelectorAll<HTMLElement>('[data-slot="card"]')]
      .filter(card => card.getBoundingClientRect().width > 0)
      .map((card) => {
        const rect = card.getBoundingClientRect()
        return { left: rect.left, right: rect.right }
      })
  })

  expect(boxes.length, '设置分区必须有卡片').toBeGreaterThan(1)
  const first = boxes[0]!
  for (const box of boxes) {
    expect(Math.abs(box.left - first.left), `卡片左边界不一致: ${JSON.stringify(box)}`).toBeLessThanOrEqual(1)
    expect(Math.abs(box.right - first.right), `卡片右边界不一致: ${JSON.stringify(box)}`).toBeLessThanOrEqual(1)
  }
})

test('社群群组是独立卡片', async ({ page }) => {
  await gotoApp(page, '/console/settings/site')
  await page.waitForLoadState('load')
  await expect(page.getByTestId('settings-community-groups-card')).toBeVisible()
})
