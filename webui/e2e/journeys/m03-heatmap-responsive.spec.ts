import { expect, test } from '@playwright/test'
import { loginAs } from '../fixtures/helpers'

/**
 * AMERICIUM_V1 D1(第九十二次业主令①):活跃度热图随屏幕自适应。
 *
 * 判据:
 *  - 375 档:格宽 = 10px 地板,内容在 HScroll 内滑动,页级零横滚;
 *  - 1440 档:格宽 > 10px(宽屏拉伸);
 *  - 锚 = 纯 CSS 网格的真实格几何(UNQUADTRIUM 令⑩ 退役 `data-cell-px` 与
 *    JS 钉几何后,旧锚消失 ⇒ 载体搬家按新 DOM 取实测宽,判据不缩)。
 */
test.describe('M03 活跃度热图自适应', () => {
  for (const width of [375, 768, 1440]) {
    test(`viewport ${width}: cell pitch + 页级零横滚`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 })
      await loginAs(page, 'alice', 'User#12345', '/usage')
      const layer = page.locator('[data-testid="activity-content"] [role="img"]').first()
      await expect(layer).toBeVisible({ timeout: 10_000 })
      const box = await layer.boundingBox()
      expect(box, '命中格必须可量几何').not.toBeNull()
      const cell = Math.round(box!.width)
      expect(cell).toBeGreaterThanOrEqual(10)
      // 纯 CSS 轨道 = minmax(10px, 1fr):窄档取地板 10~12(余量均摊),宽档拉伸 > 10。
      if (width === 375) expect(cell, '窄档应贴近 10px 地板').toBeLessThanOrEqual(12)
      if (width === 1440) expect(cell).toBeGreaterThan(10)
      const overflow = await page.evaluate(() =>
        document.documentElement.scrollWidth - document.documentElement.clientWidth)
      expect(overflow, '页级不得出现横向滚动').toBeLessThanOrEqual(0)
    })
  }
})
