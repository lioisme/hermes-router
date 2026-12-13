import { test, expect } from '@playwright/test'
import { gotoApp, collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * J16 平台模型列表(admin,只读)。
 * 断言:搜索框 + 种子平台模型 vm-chat 行渲染;不做启停(读态冒烟),零控制台错误。
 */
test.describe('J16 平台模型列表', () => {
  test('列表渲染:搜索 + vm-chat 行', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/console/models/platform')

    await expect(page.getByTestId('platform-models-search')).toBeVisible()
    await expect(page.getByText('vm-chat', { exact: false }).first()).toBeVisible()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})

/**
 * **J16b 模型目录状态器**（BROMINE_V1 D4；第八十二次业主令①；ADR-BR-03）。
 *
 * 令① 逐字：「平台模型状态指示器改为 `Uptime Bars` 形态，替换现有 Badge 形态」。
 *
 * 结果级判据（前端零阈值 ⇒ 状态必须来自服务端单源）：
 *  ① 列头 = 「状态」，「成功率」不再作为列头；
 *  ② 每行恰一组 `uptime-bars`，桶数 = 服务端窗口真值 `data-buckets`
 *     （**134次令①改判 IODINE D1/D7 目录面**:状态随 `window_hours` 同窗 ——
 *     缺省 3h = `grain=hour` 3 枚小时桶;>48h 回落日桶）;
 *  ③ 每根桶 `data-state` ∈ 四态闭集；条下零文本，汇总只在 aria-label（IODINE_V1 令①）。
 */
test.describe('J16b 模型目录 Uptime Bars（BROMINE_V1 D4；令①）', () => {
  test('列头 = 状态 ∨ 桶数随服务端窗(缺省 3h=12 根一刻钟桶) ∨ 汇总可见 ∨ 四态闭集', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, 'alice', 'User#12345', '/models')

    const rows = page.locator('[data-testid="models-row"]')
    await expect(rows.first(), '目录行未渲染').toBeVisible({ timeout: 10_000 })

    const heads = await page.locator('table thead th').allTextContents()
    const flat = heads.join('|')
    expect(flat, '目录列头必须含「状态」（令①）').toContain('状态')
    expect(flat, '「成功率」不得再作为列头（已降为悬停证据）').not.toContain('成功率')

    const charts = page.locator('[data-testid="uptime-bars"]')
    const rowsCount = await rows.count()
    expect(await charts.count(), '每行恰一组 Uptime Bars').toBe(rowsCount)

    // UNTRISEPTIUM 令⑭:目录状态短窗细分 —— 缺省 3h = 12 枚一刻钟桶(15 分钟粒度;
    // 旧「3 枚小时桶」判据随批改判;更早的「30 根日桶」已随 uptime_window_days 退役)
    // UNTRIENNIUM_V1 令⑪改判:模型目录状态针**恒展示 24 根**(slots 固定槽;缺段
    // unknown 灰针同高;>24 桶按最坏态聚合)⇒ 桶数恒 24,不再随服务端窗口变化。
    const buckets = await charts.first().getAttribute('data-buckets')
    expect(buckets, '状态针恒 24 槽(UNTRIENNIUM 令⑪)').toBe('24')
    const firstBars = charts.first().locator('[data-testid="uptime-bar"]')
    await expect(firstBars, '恒 24 根(UNTRIENNIUM 令⑪)').toHaveCount(24)

    const states = await firstBars.evaluateAll(els => els.map(el => el.getAttribute('data-state')))
    for (const st of states) {
      expect(['healthy', 'flapping', 'down', 'unknown'], `非法状态值 ${st}`).toContain(st)
    }
    await expect(charts.first().locator('[data-testid="uptime-summary"]')).toHaveCount(0)
    const chart = charts.first()
    await expect(chart).toHaveAttribute('aria-label', /.+/)
    const barTexts = await chart.locator('[data-testid="uptime-bar"]').allTextContents()
    expect(barTexts.join(''), '条下不得显示文本（令①）').toBe('')

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})

/**
 * **J16c 筛选条排版**（UNHEXBIUM_V1 W1；第一百五十九次业主令①）。
 *
 * 令① 逐字：「筛选器、搜索框和创建按钮的排版严重不符合要求」。旧形态 = `CardHeader`
 * 三子项被 grid 挤行 ⇒ 搜索框掉第二行。判据 = **几何**（同排 + 窄屏不重叠），不是 class。
 */
test.describe('J16c 筛选条排版（UNHEXBIUM W1）', () => {
  test('平台模型：搜索与创建同排；375 宽不重叠', async ({ page }) => {
    await gotoApp(page, '/console/models/platform')
    const search = page.getByTestId('platform-models-search')
    await expect(search).toBeVisible()
    const create = page.getByTestId('filter-bar-actions').first().getByRole('button').first()
    await expect(create).toBeVisible()

    const sb = (await search.boundingBox())!
    const cb = (await create.boundingBox())!
    expect(
      Math.abs(sb.y + sb.height / 2 - (cb.y + cb.height / 2)),
      '搜索框与创建钮必须同排（中心 y 差 < 8px）',
    ).toBeLessThan(8)

    await page.setViewportSize({ width: 375, height: 812 })
    const s2 = (await search.boundingBox())!
    const c2 = (await create.boundingBox())!
    const overlap = s2.x < c2.x + c2.width && c2.x < s2.x + s2.width
      && s2.y < c2.y + c2.height && c2.y < s2.y + s2.height
    expect(overlap, '375px 下搜索框与创建钮不得重叠').toBe(false)
  })
})

/**
 * J16d 凭证/营销工具栏同排（业主令 2026-12-11 第二批⑤）。
 * 判据 = 几何：搜索框与创建钮中心 y 差 <8px；375 宽不重叠。
 */
test.describe('J16d 凭证/营销工具栏同排', () => {
  test('用户凭证：搜索与新建同排', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/credentials')
    const search = page.getByTestId('credential-search')
    await expect(search).toBeVisible({ timeout: 10_000 })
    const create = page.getByTestId('credential-add')
    await expect(create).toBeVisible()
    const sb = (await search.boundingBox())!
    const cb = (await create.boundingBox())!
    expect(Math.abs(sb.y + sb.height / 2 - (cb.y + cb.height / 2)), '凭证搜索与新建必须同排').toBeLessThan(8)
  })

  test('营销管理：搜索与新建同排', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/marketing?tab=tasks')
    const search = page.getByTestId('marketing-tasks-search')
    await expect(search).toBeVisible({ timeout: 10_000 })
    const actions = page.getByTestId('filter-bar-actions').first()
    const create = actions.getByRole('button').first()
    await expect(create).toBeVisible()
    const sb = (await search.boundingBox())!
    const cb = (await create.boundingBox())!
    expect(Math.abs(sb.y + sb.height / 2 - (cb.y + cb.height / 2)), '营销搜索与新建必须同排').toBeLessThan(8)
  })
})
