import { expect, test } from '@playwright/test'
import { adminApi, adminToken, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * MAGNESIUM_V1 D5(业主令⑤):用户域数据分析旅程。
 *
 * 判据(真网关 + 真前端):
 *  * 「数据分析」Tab:增长柱/活跃折线各占整行 + 一张「分布」卡三扇形(邮箱/域名/第三方);
 *  * 邮箱扇形含「未绑定」一类(现场创建一个无邮箱用户);
 *  * 区间档切换后图表仍常驻(不卸载)。
 */
test.describe('用户分析 (MAGNESIUM_V1)', () => {
  test('四图并出 + 未绑定邮箱入图 + 区间切换常驻', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/users')
    const token = await adminToken(page)
    const api = adminApi(page, token)

    // 无邮箱用户(邮箱为可选字段)——保证「未绑定」扇区有量。
    const username = `an${Date.now().toString(36).slice(-4)}`
    const created = await api.post('/api/v1/admin/users', { username, password: 'User#12345' })
    expect(created.status(), await created.text()).toBe(201)

    // 活跃度:alice 真调一次(种子已注资)。
    const login = await page.request.post('/api/v1/auth/login', {
      data: { username: env.users.user, password: env.users.password },
    })
    expect(login.ok()).toBeTruthy()
    const { access_token: aliceToken } = await login.json()
    const call = await page.request.post('/v1/chat/completions', {
      headers: { Authorization: `Bearer ${aliceToken}` },
      data: { model: 'vm-chat', messages: [{ role: 'user', content: 'analytics seed' }], stream: false },
    })
    expect(call.ok(), await call.text()).toBeTruthy()

    await gotoApp(page, '/console/users?view=email')
    await expect(page.getByTestId('users-analytics-growth')).toBeVisible({ timeout: 15_000 })
    await expect(page.getByTestId('users-analytics-activity')).toBeVisible()
    await expect(page.getByTestId('users-analytics-distribution')).toBeVisible()
    await expect(page.getByTestId('users-analytics-email')).toBeVisible()
    await expect(page.getByTestId('users-analytics-provider')).toBeVisible()
    await expect(page.getByTestId('users-analytics-oauth')).toBeVisible()
    await expect(page.getByTestId('users-analytics-email')).toContainText('未绑定')

    // 分布卡不得裁切:Card 无内部溢出,三扇图例完整落在卡内(业主令②)。
    const distribution = page.getByTestId('users-analytics-distribution')
    const geometry = await distribution.evaluate((root) => {
      const card = (root.matches('[data-slot="card"]')
        ? root
        : root.querySelector('[data-slot="card"]')) as HTMLElement | null
      if (!card) return { ok: false, why: 'card missing' }
      const cardRect = card.getBoundingClientRect()
      const legends = [...root.querySelectorAll<HTMLElement>('[data-testid="pie-legend"]')]
      const overflow = card.scrollHeight - card.clientHeight
      const outside = legends
        .map(l => Math.round(l.getBoundingClientRect().bottom - cardRect.bottom))
        .filter(d => d > 1)
      return {
        ok: overflow <= 1 && legends.length === 3 && outside.length === 0,
        overflow,
        legends: legends.length,
        outside,
        cardH: card.clientHeight,
        scrollH: card.scrollHeight,
      }
    })
    expect(geometry.ok, `distribution card must not clip charts/legends: ${JSON.stringify(geometry)}`).toBe(true)

    // 区间切换:图表常驻(不回到骨架);7 天后 KPI 仍在。
    await page.getByTestId('users-analytics-range').click()
    await page.getByTestId('users-analytics-range-option-7d').click()
    await expect(page.getByTestId('users-analytics-growth')).toBeVisible()
    await expect(page.getByText('总用户').first()).toBeVisible()
  })
})
