import { expect, test } from '@playwright/test'
import { env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * CAESIUM_V1 D8 / 业主要求⑧「刷新时不要闪烁；侧栏和 Appbar 必须是固定的框架」。
 *
 * 结果判据(全部在真浏览器里量,不用代码代理指标):
 *  ① 视口级零滚动 —— 文档 `scrollTop` 恒 0,宿主 `#app-scroll` 真滚(量程自证);
 *  ② 滚动条只归内容区 —— 宿主**顶边必须贴在 Appbar 下缘**:滚动条画在宿主的
 *     右缘、自其顶边起,故「盖住 Appbar」与「宿主顶边在 Appbar 之上」等价。
 *     旧形态把 Appbar 放在宿主内部(SidebarInset 即宿主),该断言必红 = 本臂存在理由;
 *  ③ 视口级零横滚(backstop 不得掩盖真实几何越界)+ 视口高度不被内容撑大。
 *
 * ⚠ 载体随 V50 改判:滚动宿主自 `SidebarInset` 下移到**内容层**(Appbar 变兄弟),
 *   所以本 spec 只认 `#app-scroll` 这个 id,不认「inset 就是宿主」的形状。
 */

const ROUTES = ['/usage', '/console/usage']
const VIEWPORT_H = 560

/**
 * 侧栏条目的**唯一稳定钩子** = `a[data-sidebar="menu-button"]`。
 *
 * ⚠ 不可用 `data-slot="sidebar-menu-button"`:带 `:tooltip` 的条目走 `SidebarMenuButton.vue:29`
 * 的 Tooltip 分支,`TooltipTrigger as-child` 把自己的 `data-slot="tooltip-trigger"`
 * **合并到同一枚 `<a>` 上并覆盖**前者(实测 `[data-slot="sidebar-menu-button"]` 命中 0,
 * 而 `data-sidebar="menu-button"` 命中 19 ⇒ jsdom 里因浮件套件被桩掉而看不到此覆盖)。
 */
const navItem = (href: string) =>
  `a[data-sidebar="menu-button"][href="${href}"]`

test.describe('f02 框架与首帧稳定 (CAESIUM D8)', () => {
  test.use({ viewport: { width: 1280, height: VIEWPORT_H } })

  test('纵向滚动归框架宿主：视口级零滚动且宿主顶边在 Appbar 之下', async ({ page }) => {
    // 以 admin 登录:清单含 `/console/usage`,而项目 storageState = user.json(非 admin)
    // ⇒ 直接 gotoApp 会被守卫弹到 /403 裸壳(无 AppShell ⇒ 无宿主),判据量的是重定向页。
    await loginAs(page, env.users.admin, env.users.adminPassword, ROUTES[0])
    for (const route of ROUTES) {
      await gotoApp(page, route)
      const geo = await page.evaluate(() => {
        const host = document.getElementById('app-scroll')
        const header = document.querySelector('header')
        if (!host || !header) return null
        host.scrollTop = host.scrollHeight
        const hr = host.getBoundingClientRect()
        const hea = header.getBoundingClientRect()
        return {
          top: Math.round(host.scrollTop),
          max: Math.round(host.scrollHeight - host.clientHeight),
          docScroll: Math.round(document.documentElement.scrollTop + document.body.scrollTop),
          hostTop: Math.round(hr.top),
          hostRight: Math.round(hr.right),
          headerBottom: Math.round(hea.bottom),
          headerRight: Math.round(hea.right),
          vw: window.innerWidth,
          vh: window.innerHeight,
          hOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        }
      })
      expect(geo, `宿主 #app-scroll 或 Appbar 不存在(${route};被守卫弹到裸壳?)`).not.toBeNull()
      // ① 视口级零滚动:文档不承载 scrollTop(框架化的定义性事实)
      expect(geo!.docScroll, `${route}: 文档仍在滚动(未框架化)`).toBe(0)
      // 量程自证:内容不够长 = 判据不可证(伪绿)。滚到 max 再比,**不写固定像素** ——
      // 固定值会被浏览器夹回,把「种子数据量」冒充成「产品缺陷」(本文件旧形态即此)。
      expect(geo!.max, `${route}: 宿主可滚量程 ${geo!.max}px = 判据不可证(伪绿)`)
        .toBeGreaterThan(200)
      expect(geo!.top, '宿主没真的滚动').toBeGreaterThan(200)
      // ② 滚动条不得进入 Appbar 一带:宿主顶边 ≥ Appbar 底缘(容 1px 亚像素)
      expect(geo!.hostTop, `${route}: 宿主顶边 ${geo!.hostTop} 在 Appbar 下缘 ${geo!.headerBottom} 之上`)
        .toBeGreaterThanOrEqual(geo!.headerBottom - 1)
      //    且宿主与 Appbar 同右缘(同块框架的内容区,不是页面里的小滚区)
      expect(Math.abs(geo!.hostRight - geo!.headerRight), `${route}: 宿主与 Appbar 右缘不对齐`)
        .toBeLessThanOrEqual(2)
      // ③ 视口级零横滚 + 视口不被撑高
      expect(geo!.hOverflow, `${route}: 视口级横向溢出 ${geo!.hOverflow}px`).toBeLessThanOrEqual(1)
      expect(geo!.vh, `${route}: 视口高度被内容撑大`).toBeLessThanOrEqual(VIEWPORT_H)
    }
  })

  test('Appbar 常驻且随框架存活：管理端与非管理端各自有条目', async ({ page }) => {
    /**
     * 判据必须**可重试**且**按身份锁定条目**:
     *  - 旧形态 `expect(locator.count()).toBeGreaterThan(0)` 取一次快照 —— 而 `loginAs`
     *    只做 `domcontentloaded` + `#app` 可见,会话 probe 尚未落定 ⇒ `chromeIsAdmin`
     *    仍 false ⇒ 业务组整组不渲染 ⇒ 实测恒 0(拿测试驱动器的时序冒充产品缺陷)。
     *  - 条目按 **href** 锁(文案随语种变,href 不变 = 稳定身份;钩子见 `navItem` 注)。
     */
    // admin 态:业务组条目在位
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/users')
    // RUBIDIUM_V1 D1:侧栏一级条目 = 合并页;计划为 Tab 不再一级
    // WO-153 令③/④:商贸宿主退役 ⇒ 兑换码独立一级条目(`/console/redeem-codes`)
    for (const href of ['/console/usage', '/console/redeem-codes', '/console/models']) {
      await expect(page.locator(navItem(href)), `管理端侧栏缺条目 ${href}`).toBeVisible()
    }
    const headerBox = await page.locator('header').boundingBox()
    expect(headerBox?.width, 'Appbar 宽度未铺满框架').toBeGreaterThan(1000)

    // 非 admin:管理条目缺位、个人条目在位(CAESIUM D11 要求⑪:密钥已归工作台)
    await loginAs(page, 'alice', 'User#12345', '/usage')
    await expect(page.locator(navItem('/console/users')), '非 admin 不得看见用户管理条目')
      .toHaveCount(0)
    await expect(page.locator(navItem('/keys')), 'API 密钥必须对非 admin 在位').toBeVisible()
  })

  test('首帧到稳态零高度跳变(挂载不押在网络往返上)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/usage')
    const content = page.locator('#main-content')
    await expect(content, '登录后内容区必须存在').toBeVisible()
    // 稳态基线
    const stable = await content.evaluate(el => el.getBoundingClientRect().height)
    expect(stable).toBeGreaterThan(0)
    // 再刷新一次:宿主**一出现就量**(不等网络往返、不等数据落位)⇒
    // 首帧高度必须已经是终态。
    // ⚠ 旧形态在 `reload()` 返回后立刻 `evaluate` 取一次快照:那一刻框架可能尚未挂载,
    // 量到的是「元素不存在」而非「高度跳变」⇒ 判据把**自己的竞态**当缺陷报
    // (入口 chunk 从 635 KB 涨到 694 KB 后,该臂即由绿转红,而现实并无闪白屏)。
    // 现在把「等待挂载」与「判定高度」分开,两件事都还在判。
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(content, '刷新后内容区未挂载 = 白屏').toBeVisible()
    const first = await content.evaluate(el => el.getBoundingClientRect().height)
    expect(first, '宿主已挂载却零高 = 先空一帧再整页出现').toBeGreaterThan(0)
    expect(first, `首帧与稳态不同高(${first} vs ${stable}) = 高度跳变`).toBe(stable)
  })
})
