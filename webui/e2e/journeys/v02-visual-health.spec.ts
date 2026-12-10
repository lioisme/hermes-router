import { test, expect, type Page } from '@playwright/test'
import { env, loginAs, collectConsoleErrors } from '../fixtures/helpers'

/**
 * T9 §4 视觉健康度(桌面 + 移动两 project)。
 *
 * 数据页逐轮数据不同,不做像素 diff;改断言**渲染健康度**:
 * ① 未被重定向到 /login 或 /403(鉴权/守卫正常);② `#app` 挂载且主内容区
 * 实际撑起像素高度(根除白屏/错误边界);③ 全程零控制台错误。
 * 移动 project(375×812)额外断言正文未发生**整页横向溢出**(响应式收口)。
 */
interface Target { role: 'user' | 'admin', path: string, marker: string }

const TARGETS: Target[] = [
  { role: 'user', path: '/usage', marker: 'main' },
  // RADON_V1 D9:用户数据页健康度改锚「实例目录」。
  { role: 'user', path: '/credentials', marker: 'main' },
  { role: 'user', path: '/wallet', marker: 'main' },
  { role: 'user', path: '/keys', marker: 'main' },
  { role: 'admin', path: '/console/models/platform', marker: 'main' },
  { role: 'admin', path: '/console/users', marker: 'main' },
  { role: 'admin', path: '/console/settings', marker: 'main' },
]

async function settle(page: Page) {
  await page.waitForLoadState('networkidle')
  await page.waitForTimeout(600)
}

test.describe('V2 数据页视觉健康度', () => {
  for (const [idx, tg] of TARGETS.entries()) {
    test(`健康度#${idx + 1} ${tg.role} ${tg.path}`, async ({ page, viewport }) => {
      const errors = collectConsoleErrors(page)
      const pw = tg.role === 'admin' ? env.users.adminPassword : env.users.password
      const user = tg.role === 'admin' ? env.users.admin : env.users.user
      await loginAs(page, user, pw, tg.path)

      // ① 未跳登录/403
      expect(page.url()).not.toMatch(/\/(login|403)(\?|$)/)
      // ② 挂载 + 主内容实际渲染(高度撑开)
      await settle(page)
      await expect(page.locator('#app')).toBeVisible()
      const main = page.locator(tg.marker).first()
      await expect(main).toBeVisible()
      const box = await main.boundingBox()
      expect(box && box.height, `${tg.path} 主内容区未撑起高度(疑白屏)`).toBeTruthy()
      expect(box!.height, `${tg.path} 主内容区过小`).toBeGreaterThan(80)

      // ③ 移动视口:无整页横向溢出
      if (viewport && viewport.width <= 480) {
        const overflow = await page.evaluate(() =>
          document.documentElement.scrollWidth - document.documentElement.clientWidth)
        expect(overflow, `${tg.path} 移动端横向溢出 ${overflow}px`).toBeLessThanOrEqual(1)
      }

      expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
    })
  }
})
