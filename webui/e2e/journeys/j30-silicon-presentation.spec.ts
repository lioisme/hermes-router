import { expect, test, type Page } from '@playwright/test'
import { env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * SILICON_V1(第四十二次业主后令)呈现终局判据 —— 只放**本令新立**的可见结果:
 *
 *  * **AC-3 悬停与时间区间解耦**(令③):unovis 十字线缺省带 `visibilityThreshold: 0.35`
 *    的**静默**视口闸,而图表容器几何随档位变(桶数 → 内容宽 → 横滚条 → 高度)
 *    ⇒「能不能出提示」被时间区间间接决定。判据 = 在**半可见**位置悬停必出提示,
 *    且切到「近 24 小时」档后**仍然**出(旧形态此档必不出)。
 *  * **AC-7 流动墙两轨反向**(令④):旧形态 `.marquee-right` 同时设了
 *    `animation-direction: reverse` **和**反向 keyframes ⇒ 两次取反 = 原方向。
 *    判据 = 两轨同窗位移符号相反(不读 CSS 值,读**真实位移**)。
 *  * **AC-9 服务地址**(令⑧):侧栏零该条目;旧路由 redirect 到设置 API 分区;
 *    分区内即完整管理卡(不再有独立页)。
 *  * **AC-10 邀请链接纵排**(令⑨):宽屏(1440)下标签与值轨**纵排**(旧形态只在
 *    `<64rem` 媒体查询里纵排 ⇒ 宽屏恒横排)。
 */

/** 取本窗口内该页发出的排行榜请求(按序)。 */
function rankingsRequests(page: Page): URL[] {
  const seen: URL[] = []
  page.on('request', (r) => {
    if (r.method() === 'GET' && new URL(r.url()).pathname.endsWith('/api/v1/analytics/rankings')) {
      seen.push(new URL(r.url()))
    }
  })
  return seen
}

/** 两帧之间某元素的水平位移(px);用于「两轨方向相反」判据。
 *  组件内部同名轨道可能有多个变体(原始 / aria-hidden / cloned)⇒ 取首枚。 */
async function horizontalShift(page: Page, selector: string, gapMs: number): Promise<number> {
  const a = await page.locator(selector).first().boundingBox()
  await page.waitForTimeout(gapMs)
  const b = await page.locator(selector).first().boundingBox()
  if (!a || !b) return 0
  return b.x - a.x
}

test.describe('SILICON 呈现终局(第四十二次业主后令)', () => {
  test('AC-3 悬停提示与时间区间解耦:半可见位置必出提示,切「近 24 小时」档仍出', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/rankings')
    await expect(page.locator('[data-testid="ranking-boards"]')).toBeVisible()

    // 判据函数:把图表滚到**半可见**(视口内可见比 ≈0.35 上下 —— 正是旧闸的临界区),
    // 悬停柱体,要求 tooltip 必须浮现。
    async function hoverAtHalfVisible(dim: string, tag: string) {
      const board = page.locator(`[data-ranking-dim="${dim}"]`)
      const chart = board.locator('[data-testid="ranking-chart"]')
      await chart.scrollIntoViewIfNeeded()
      // 故意把图表再滚下去一半:容器只有约半幅落在视口内 = 旧形态 `visibilityThreshold`
      // 判「不在视口」的区间(实测过 0.35 闸的临界带)。
      await page.evaluate(() => window.scrollBy(0, 120))
      await page.waitForTimeout(120)
      const box = await chart.boundingBox()
      expect(box, `${dim} 图表无几何 ⇒ 悬停无从谈起`).toBeTruthy()
      await page.mouse.move(box!.x + box!.width * 0.45, box!.y + box!.height * 0.5)
      await page.mouse.move(box!.x + box!.width * 0.5, box!.y + box!.height * 0.45)
      const tip = board.locator('[data-vis-xy-container] div[class*="tooltip"]').first()
      await expect(tip, `[${tag}] ${dim} 半可见位置悬停必须出提示(静默视口闸已关)`).toBeVisible({ timeout: 4000 })
    }

    for (const dim of ['model', 'model_vendor', 'client']) {
      await hoverAtHalfVisible(dim, 'default')
    }

    // 切「近 24 小时」档(24 桶小时柱 ⇒ 内容宽 864px > 视口 ⇒ 横滚条出现 ⇒ 几何变化)
    const seen = rankingsRequests(page)
    await page.locator('[data-testid="ranking-range"]').click()
    await page.locator('[data-testid="ranking-range-option-24h"]').click()
    await expect.poll(() => seen.filter(r => r.searchParams.get('granularity') === 'hour').length, { message: '切近 24 小时未换小时桶' }).toBeGreaterThan(0)
    await page.waitForTimeout(400)
    for (const dim of ['model', 'model_vendor', 'client']) {
      await hoverAtHalfVisible(dim, '24h')
    }
  })

  test('AC-3b 缺省档词面 = 「近 24 小时」而非「今天」(V274)', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/rankings')
    await page.locator('[data-testid="ranking-range"]').click()
    const btn = page.locator('[data-testid="ranking-range-option-24h"]')
    await expect(btn, '档位键必须是 24h(SILICON D4 改判)').toHaveCount(1)
    await expect(btn).toContainText(/24/)
    await expect(page.locator('[data-testid="ranking-range-option-today"]'), '旧「今天」档必须物理退役').toHaveCount(0)
  })

  test('AC-7 流动墙两轨位移符号相反(第一排向左 / 第二排向右)', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/rankings')
    const marquee = page.locator('[data-testid="vendor-marquee"]')
    await marquee.scrollIntoViewIfNeeded()
    await expect(marquee.locator('[data-marquee-tile]').first()).toBeVisible()
    // TERBIUM_V1 D6(令⑰):跑马灯换 vue3-marquee —— 两轨 = 两枚组件实例
    // (.vue3-marquee 根);第 0 轨 direction=normal(向左)、第 1 轨 direction=reverse
    // (向右),位移符号相反由 prop 声明保证。内部 .marquee 克隆数随组件实现,只判
    // 实例数(2)与真实位移符号。
    await expect(marquee.locator('.vue3-marquee')).toHaveCount(2) // 两轨各一组件实例
    // 采样 3 轮取符号稳定性(单帧可能撞在动画端点);每轨取**原始轨道**(排除
    // 组件内部 `.cloned` 克隆;两枚同向位移,取原始即可)
    const dl: number[] = []
    const dr: number[] = []
    for (let i = 0; i < 3; i += 1) {
      dl.push(await horizontalShift(page, '[data-testid="vendor-marquee"] .vue3-marquee:nth-child(1) .marquee:not(.cloned)', 700))
      dr.push(await horizontalShift(page, '[data-testid="vendor-marquee"] .vue3-marquee:nth-child(2) .marquee:not(.cloned)', 700))
    }
    const sign = (v: number) => (v > 0.5 ? 1 : v < -0.5 ? -1 : 0)
    const sl = sign(dl.reduce((a, b) => a + b, 0))
    const sr = sign(dr.reduce((a, b) => a + b, 0))
    expect(sl, `左轨必须向左(实测位移 ${dl.join(',')})`).toBe(-1)
    expect(sr, `右轨必须向右(实测位移 ${dr.join(',')};两轨同向 = D6b 病灶)`).toBe(1)
  })

  test('AC-9 服务地址:侧栏零条目 + 旧路由 redirect 到设置 API 分区', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/settings/api')
    // ① 设置 API 分区内即完整管理卡(不再有独立页)
    await expect(page.locator('[data-testid="ingress-lines-loading"]').or(page.locator('table'))).toBeVisible()
    // ② 旧路由 redirect:落点仍是设置 API 分区(书签不破)
    await gotoApp(page, '/console/ingress-lines')
    await expect(page).toHaveURL(/\/console\/settings\?view=api$/)
    await expect(page.getByRole('tab', { name: 'API' })).toHaveAttribute('aria-selected', 'true')
    // ③ 侧栏零「服务地址」条目(该功能不再占一级导航位)
    const nav = page.locator('[data-sidebar="sidebar"]')
    await expect(nav.getByRole('link', { name: /服务地址/ })).toHaveCount(0)
  })

  test('AC-10 邀请链接块纵排(宽屏亦然)', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await loginAs(page, env.users.admin, env.users.adminPassword, '/invites')
    const block = page.locator('[data-copyable-value][data-layout="stacked"]')
    await expect(block, '邀请链接块必须显式纵排档').toHaveCount(1)
    const label = block.locator('> *').first()
    const track = block.locator('[data-slot="input-group"]')
    const lb = await label.boundingBox()
    const tb = await track.boundingBox()
    const bb = await block.boundingBox()
    expect(lb && tb && bb, '纵排判据需要两侧几何').toBeTruthy()
    expect(
      tb!.y,
      `值轨必须落在标签**下方**(标签底 ${lb!.y + lb!.height} vs 值轨顶 ${tb!.y};横排 = D9 病灶)`,
    ).toBeGreaterThanOrEqual(lb!.y + lb!.height - 1)
    expect(tb!.width, '值轨独占整行宽(≥ 容器 90%)').toBeGreaterThanOrEqual(bb!.width * 0.9)
  })
})
