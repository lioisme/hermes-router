import { expect, test } from '@playwright/test'
import { gotoApp } from '../fixtures/helpers'

/**
 * NICKEL_V1 D1/D7(第四十八次业主后令①⑦)· 管理导航注册表端到端。
 * RUBIDIUM_V1 D1(第五十一次业主后令①②)两层化:合并页(模型管理/商业治理/用户管理)
 * 常驻侧栏,Tab 级条目(上游/平台模型、计划/订阅/支付/兑换码、邀请关系)不上栏。
 *
 * 判据(与 vitest `admin-nav.spec.ts` / 门禁 `admin_nav_parity.mjs` 三层同判:
 * 单测吃真模块、门禁吃源码文本、本件吃**真浏览器 + 真网关**):
 *  ① 侧栏常驻三枚点名功能(第三方平台 / 邮件 / 客户端识别)且可逐枚直达;
 *  ② **CERIUM_V1 D6 改判**(业主令⑥):管理总览页退役 —— `/console` redirect 到
 *     提供商页(书签腿零 404),页面载体与「管理总览」侧栏条目零残留;
 *  ③ 排行榜页(公网可开放面)**零管理入口**(令⑦)。
 */
const NAMED = [
  { path: '/console/oauth', name: '第三方平台' },
  { path: '/console/mail', name: '邮件' },
  { path: '/console/identification', name: '识别管理' },
] as const

/**
 * ACTINIUM_V1 D12(AC-37):原 `SIDEBAR_IDS` 常量是**死断言**(定义后 `void` 掉),
 * 且比注册表少 3 条(`platform-account` / `payments` / `routing` —— 侧栏实际有)。
 * 现:① 以**真实 DOM 条目集**为准做计数自证;② 把曾漏掉的条目逐枚断言在位。
 * (不跨边界 import `lib/adminNav.ts`:e2e 侧无 vite 别名,真浏览器判据也不该吃源码常量。)
 * 平台账户页退役后其侧栏条目随功能删除,本清单只剩 payments / routing 两条。
 */
const PREVIOUSLY_MISSING = ['/console/payments', '/console/routing'] as const

test.describe('NICKEL D1/D7 管理导航', () => {
  test('三枚点名功能常驻侧栏且逐枚直达', async ({ page }) => {
    await gotoApp(page, '/console/models/platform')
    // 出厂态侧栏 = 图标轨道(FRANCIUM D6 改判;`collapsible="icon"` ⇒ 可见可点):
    // 仍先展开一次,判据要的是「一级入口在位且可点」的**稳定**形态。
    await page.locator('[data-sidebar="trigger"]').click()
    const menu = '[data-sidebar="menu-button"]'
    for (const item of NAMED) {
      const link = page.locator(`${menu}[href="${item.path}"]`)
      await expect(link, `${item.name} 必须常驻侧栏(令①:入口不得只住他页内链)`).toHaveCount(1)
      await link.click()
      await expect(page).toHaveURL(new RegExp(item.path.replace(/\//g, '\\/')))
      await expect(page.locator('#app')).toBeVisible()
    }
  })

  test('总览页退役(CERIUM D6):/console redirect 管理域首条目 · 载体与条目零残留', async ({ page }) => {
    await gotoApp(page, '/console')
    // 书签腿:`/console` 落到管理域首个一级条目(133次令③ 装配链序 = 全局用量),零 404
    await expect(page).toHaveURL(/\/console\/usage/)
    await expect(page.locator('#app')).toBeVisible()
    // 展开侧栏验证:一级条目集齐且**零**「管理总览」条目(redirect 不上栏)
    await page.locator('[data-sidebar="trigger"]').click()
    const menu = '[data-sidebar="menu-button"]'
    // 2026-12-13 营销合并:礼品/任务/活动/兑换码 = 同一「营销管理」一级条目
    // (旧 `/console/redeem-codes` 与 `/console/commerce*` 仅书签 redirect,不上栏)。
    for (const href of ['/console/models', '/console/marketing', '/console/usage', '/console/users', '/console/settings']) {
      await expect(page.locator(`${menu}[href="${href}"]`), `侧栏一级条目 ${href} 必须在位`).toHaveCount(1)
    }
    // RADIUM_V1 D3(令②⑤):提供商管理 = 一级条目(卡片网格 → 三面)
    await expect(page.locator(`${menu}[href="/console/providers"]`), '提供商条目必须在位(RADIUM D3)').toHaveCount(1)
    await expect(page.locator(`${menu}[href="/console"]`), '总览条目不得上栏(CERIUM D6)').toHaveCount(0)
    // Tab 级四枚不上栏(一级入口 = 所属合并页侧栏条)
    await expect(page.locator(`${menu}[href="/console/commerce/subscriptions"]`)).toHaveCount(0)
    // 采集自证 + 曾漏三条逐枚在位(禁第二份名单:判据吃真 DOM)
    const sidebarHrefs = await page.locator('[data-sidebar="menu-button"][href]').evaluateAll(
      els => els.map(e => e.getAttribute('href') ?? ''),
    )
    expect(sidebarHrefs.length, '侧栏条目集不得为空(空 = 判据空转)').toBeGreaterThan(8)
    for (const path of PREVIOUSLY_MISSING) {
      expect(sidebarHrefs, `侧栏缺一级入口 ${path}`).toContain(path)
    }
  })

  test('排行榜页零管理入口(令⑦:管理入口禁入公共/用户域)', async ({ page }) => {
    await gotoApp(page, '/rankings')
    await expect(page.locator('[data-testid="ranking-boards"], [data-testid="ranking-empty"]').first()).toBeVisible()
    // 旧形态的客户端识别入口(testid 已随本令删除)与任何 /console 链接
    await expect(page.locator('[data-testid="ranking-client-identification"]')).toHaveCount(0)
    // 范围 = **页面内容区**(`#main-content`):外壳侧栏是管理域自身的一级导航,不在禁令面内
    await expect(page.locator('#main-content a[href^="/console"]')).toHaveCount(0)
  })

  /**
   * 平台账户页退役后:旧书签 `/console/platform-account` 落支付治理「钱包流水」
   * Tab;流水端点必须 200(空库 = 空态,不 404 不白屏)。
   */
  test('平台账户书签重定向:钱包流水 Tab 与端点真通', async ({ page }) => {
    const ledgerResp = page.waitForResponse(
      r => r.url().includes('/api/v1/admin/wallet/transactions') && r.request().method() === 'GET',
    )
    await gotoApp(page, '/console/platform-account')
    await expect(page).toHaveURL(/\/console\/payments\?view=wallet/)
    const resp = await ledgerResp
    expect(resp.status(), '钱包流水端点必须 200').toBe(200)
    await expect(page.getByTestId('platform-ledger-search')).toBeVisible()
  })
})
