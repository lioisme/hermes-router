import { expect, test, type APIRequestContext, type Page } from '@playwright/test'
import { env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * NOBELIUM_V1 D6/D8(第九十九次业主令③ · AC-40):移动端八面列表契约。
 *
 * 判据(375×812,真网关 + 真浏览器):
 *  (i)   每面**页级零横滚**(≤2px 亚像素容差);
 *  (ii)  表格面:表体首行可见,身份列(`data-col-display="identity"`)可见且文本非空;
 *  (iii) 身份列超宽时**必须有截断载体**(`.truncate` / tooltip trigger),禁 td 静默硬切;
 *  (iv)  图表面(排行榜)/ 纯指标面(用量)各自可用。
 *
 * **DUBNIUM_V1 D5(第一百零二次业主令⑤)改判**:提供商面卡片网格退役入
 * StackTable 台账 ⇒ 八面中「卡片面」归零,提供商面并入表格契约(身份列断言)。
 *
 * 面清单 = 任务书 AC-40 八面。用户面(/billing · /wallet)以 **alice** 身份访问
 * (账单为「我的调用」,管理员面恒空);控制台面再切 admin。
 */
const BASE = 375

type Kind = 'table' | 'table-first' | 'exempt' | 'rankings'

const USER_PAGES: Array<{ path: string, kind: Kind }> = [
  { path: '/models', kind: 'table' },
  { path: '/billing', kind: 'table' },
  // UNTRITRIUM 批2 B2:「两板块同表」—— 用户钱包流水无用户身份列(该列仅平台
  // 账本面板 showUser 档存在)⇒ 判据 = 首列(类型)可见且非空,零默认硬切。
  { path: '/wallet', kind: 'table-first' },
  { path: '/rankings', kind: 'rankings' },
]

const ADMIN_PAGES: Array<{ path: string, kind: Kind }> = [
  { path: '/console/models?view=platform', kind: 'table' },
  { path: '/console/models?view=upstream', kind: 'table' },
  // DUBNIUM_V1 D5(第一百零二次业主令⑤):提供商卡片网格退役入 StackTable 台账
  // ⇒ 提供商面由卡片契约改走表格契约(身份列 = 提供商名,`data-col-display="identity"`)。
  { path: '/console/providers', kind: 'table' },
  { path: '/console/usage', kind: 'exempt' },
]

/** 造一条真实调用(账单/用量列表的列表行来源;alice 钱包已在种子注资)。 */
async function seedOneCall(request: APIRequestContext) {
  const login = await request.post('/api/v1/auth/login', {
    data: { username: env.users.user, password: env.users.password },
  })
  expect(login.ok(), `m05 alice login: ${login.status()}`).toBeTruthy()
  const { access_token: token } = await login.json()
  const r = await request.post('/v1/chat/completions', {
    headers: { Authorization: `Bearer ${token}` },
    data: {
      model: 'vm-chat',
      messages: [{ role: 'user', content: 'm05 mobile list seed' }],
      stream: false,
    },
  })
  expect(r.ok(), `m05 seed call: ${r.status()} ${await r.text()}`).toBeTruthy()
}

/** 身份列静默硬切检测:超宽但无截断载体 = 红(工作区 NOBELIUM D6 判据)。 */
async function silentIdentityClips(page: Page) {
  return page.evaluate(() => {
    const bad: string[] = []
    document.querySelectorAll('[data-stack-table] [data-slot=table-body] [data-slot=table-row]').forEach((row) => {
      const cell = row.querySelector('[data-col-display="identity"]') as HTMLElement | null
      if (!cell) return
      if (cell.scrollWidth <= cell.clientWidth + 2) return
      const carrier = cell.querySelector('.truncate, [data-slot="tooltip-trigger"], [data-truncated]')
      if (!carrier) bad.push((cell.textContent ?? '').trim().slice(0, 24))
    })
    return bad
  })
}

async function assertPage(page: Page, path: string, kind: Kind) {
  await gotoApp(page, path)
  await page.waitForLoadState('load')
  await page.waitForTimeout(700)
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  )
  expect(overflow, `${path} 页级横滚 ${overflow}px`).toBeLessThanOrEqual(2)

  if (kind === 'rankings') {
    await expect(page.locator('[data-testid="ranking-board"]').first()).toBeVisible()
    const list = page.locator('[data-testid="ranking-visible-list"]')
    if (await list.count() > 0) await expect(list.first()).toBeVisible()
    return
  }

  const tableRows = page.locator('[data-stack-table] [data-slot=table-body] [data-slot=table-row]')
  const mobileRows = page.locator('[data-testid="mobile-card-list"]')
  const hasMobile = await mobileRows.count() > 0 && await mobileRows.first().isVisible().catch(() => false)
  if (hasMobile) {
    // 业主令 2026-12-11 第二批：迁移页面在窄档渲染移动卡片（容器单列、身份全值）。
    await expect(mobileRows.first(), `${path} 列表无行`).toBeVisible({ timeout: 10000 })
    const text = (await mobileRows.first().innerText()).trim()
    expect(text.length, `${path} 移动卡文本为空`).toBeGreaterThan(0)
    expect(await silentIdentityClips(page), `${path} 身份静默硬切`).toEqual([])
    return
  }
  await expect(tableRows.first(), `${path} 列表无行`).toBeVisible({ timeout: 10000 })
  if (kind === 'table') {
    const identity = tableRows.first().locator('[data-col-display="identity"]')
    await expect(identity, `${path} 身份列不可见`).toBeVisible()
    expect((await identity.innerText()).trim().length, `${path} 身份文本为空`).toBeGreaterThan(0)
    expect(await silentIdentityClips(page), `${path} 身份静默硬切`).toEqual([])
  }
  else if (kind === 'table-first') {
    const first = tableRows.first().locator('[data-col-display]').first()
    await expect(first, `${path} 首列不可见`).toBeVisible()
    expect((await first.innerText()).trim().length, `${path} 首列文本为空`).toBeGreaterThan(0)
  }
}

test.describe('m05 移动端八面列表契约(NOBELIUM 令③)', () => {
  test.use({ viewport: { width: BASE, height: 812 } })

  test('八面:零页级横滚 + 身份可见 + 无静默硬切', async ({ page, request }) => {
    test.setTimeout(120_000)
    await seedOneCall(request)

    await loginAs(page, env.users.user, env.users.password, '/billing')
    for (const { path, kind } of USER_PAGES) await assertPage(page, path, kind)

    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/users')
    for (const { path, kind } of ADMIN_PAGES) await assertPage(page, path, kind)
  })
})
