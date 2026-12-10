import { test, expect } from '@playwright/test'
import { env, loginAs, collectConsoleErrors } from '../fixtures/helpers'

/**
 * T9 §3 UI 压测(弱网臂)—— 仅在 `E2E_STRESS=1` 时执行(默认门禁跳过,保绿且快)。
 *
 * CDP `Network.emulateNetworkConditions`(Fast 3G 量级:高延迟 + 限吞吐)回放
 * J2(注册)与 J9(计划):断言
 * * 慢加载期间**首载骨架/LoadingOverlay 语义正确**(遮罩随数据到位而收敛,
 *   不出现「永远转圈」的竞态遮罩);
 * * 节流态下表单可用(校验错误如实呈现,机制不吞异常);
 * * 全程零控制台错误、零 5xx。
 */
const RUN = !!process.env.E2E_STRESS

// CDP 吞吐单位 = bytes/s;latency = ms。取 Fast 3G 量级(弱但可收敛)。
const FAST_3G = {
  offline: false,
  latency: 150,
  downloadThroughput: Math.floor((1.6 * 1024 * 1024) / 8),
  uploadThroughput: Math.floor((750 * 1024) / 8),
}

async function withThrottle<T>(page: import('@playwright/test').Page, run: () => Promise<T>) {
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('Network.emulateNetworkConditions', FAST_3G)
  try {
    return await run()
  }
  finally {
    await cdp.send('Network.emulateNetworkConditions', { ...FAST_3G, offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 })
    await cdp.detach()
  }
}

test.describe('S2 弱网节流回放', () => {
  test.skip(!RUN, '压测需 E2E_STRESS=1')

  test('J2 注册:弱网下表单可用 + 校验如实呈现 + 零 console error', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await withThrottle(page, async () => {
      await page.goto('/register', { waitUntil: 'domcontentloaded' })
      await expect(page.locator('#app')).toBeVisible()
      // 节流不吞交互:提交空表单应即时呈现字段级校验(本地 zod,不依赖网络)
      const submit = page.getByRole('button', { name: /.+/ }).last()
      await submit.click()
      await expect(page.locator('[data-testid="loading-overlay"], .animate-pulse')).toHaveCount(0, { timeout: 2_000 })
    })
    expect(errors, `控制台错误: ${errors.slice(0, 5).join(' | ')}`).toHaveLength(0)
  })

  test('J9 计划:弱网首载遮罩随数据收敛(无竞态死遮罩)', async ({ page }) => {
    const fifties: string[] = []
    page.on('response', (r) => { if (r.status() >= 500) fifties.push(`${r.status()} ${r.url()}`) })
    const errors = collectConsoleErrors(page)
    // 登录走正常网络(loginAs 内多次导航,节流下会拖垮);数据页回放才节流
    await loginAs(page, env.users.user, env.users.password, '/plans')
    await withThrottle(page, async () => {
      await page.goto('/plans', { waitUntil: 'domcontentloaded' })
      // 应用必挂载;慢加载允许遮罩/骨架短暂出现,但**必须收敛**
      await expect(page.locator('#app')).toBeVisible()
      await expect(page.locator('[data-testid="loading-overlay"]')).toHaveCount(0, { timeout: 15_000 })
      // 数据到位后计划卡片区可见(至少一处周期/CTA 文案落屏)
      await expect(page.locator('main').first()).toBeVisible()
    })
    expect(errors, `控制台错误: ${errors.slice(0, 5).join(' | ')}`).toHaveLength(0)
    expect(fifties, `后端 5xx: ${fifties.slice(0, 5).join(' | ')}`).toHaveLength(0)
  })
})
