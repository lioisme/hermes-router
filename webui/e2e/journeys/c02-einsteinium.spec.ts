import { expect, test } from '@playwright/test'
import { adminApi, adminToken, collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * EINSTEINIUM_V1 验收聚焦族(第九十六次业主令②③④):
 *  ① 公共面免登录:匿名 /about /rankings /ecosystem /models = 200 且落公共壳;
 *  ② 账户面边界:匿名 /usage 仍回登录;
 *  ③ 固定框架:公共壳顶栏在内容滚动时恒 top=0,唯一纵滚宿主 = #public-scroll;
 *  ④ 零横滚:documentElement 与宿主 scrollWidth 均不超 clientWidth;
 *  ⑤ 活跃度一体呈现:揭示门撤除时 364 枚 path 格已落位、内容已解除 inert;
 *  ⑥ 公共导航:匿名菜单含模型目录条目(127 出厂开)。
 */

const PUBLIC_ROUTES = ['/about', '/rankings', '/ecosystem', '/models'] as const

test.describe('EINSTEINIUM 公共面与一体呈现', () => {
  test('匿名公共面可达 + 公共壳 + 固定顶栏 + 零横滚', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    // 矩阵内 j25/j28 会真实翻转这三枚闸;本用例先复位为出厂开(并发窗口由
    // expect 重试吸收),避免把「邻居的负控」误判成产品缺陷。
    const api = adminApi(page, await adminToken(page))
    await api.patch('/api/v1/admin/settings', { rankings_public: true, ecosystem_public: true, models_public: true })
    await page.setViewportSize({ width: 390, height: 844 })
    for (const path of PUBLIC_ROUTES) {
      await gotoApp(page, path)
      expect(new URL(page.url()).pathname, `${path} 匿名必须停在原路径(禁回登录)`).toBe(path)
      const geo = await page.evaluate(() => {
        const de = document.documentElement
        const host = document.getElementById('public-scroll')
        const header = document.querySelector('[data-testid="app-topbar"]')
        if (!host || !header) return null
        const before = Math.round(header.getBoundingClientRect().top)
        host.scrollTop = host.scrollHeight
        return {
          before,
          after: Math.round(header.getBoundingClientRect().top),
          docScroll: Math.round(de.scrollTop + document.body.scrollTop),
          deOverflow: de.scrollWidth - de.clientWidth,
          hostOverflow: host.scrollWidth - host.clientWidth,
          hostTop: Math.round(host.getBoundingClientRect().top),
          headerBottom: Math.round(header.getBoundingClientRect().bottom),
          max: Math.round(host.scrollHeight - host.clientHeight),
        }
      })
      expect(geo, `${path}: 公共壳(#public-scroll / app-topbar)缺位`).not.toBeNull()
      expect(geo!.before, `${path}: 顶栏初始不在 0`).toBe(0)
      expect(geo!.after, `${path}: 内容滚动后顶栏移动了(固定框架失守)`).toBe(0)
      expect(geo!.docScroll, `${path}: 文档仍在滚动`).toBe(0)
      expect(geo!.deOverflow, `${path}: 页级横向溢出`).toBeLessThanOrEqual(1)
      expect(geo!.hostOverflow, `${path}: 公共宿主横向溢出`).toBeLessThanOrEqual(1)
      expect(geo!.hostTop, `${path}: 宿主顶边进入顶栏`).toBeGreaterThanOrEqual(geo!.headerBottom - 1)
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('账户面边界:匿名 /usage 仍回登录', async ({ page }) => {
    await gotoApp(page, '/usage')
    await expect(page).toHaveURL(/\/login\?next=%2Fusage|\/login\?next=\/usage/)
  })

  test('匿名菜单含模型目录(127 出厂开)', async ({ page }) => {
    const api = adminApi(page, await adminToken(page))
    await api.patch('/api/v1/admin/settings', { rankings_public: true, ecosystem_public: true, models_public: true })
    // UNTRISEPTIUM 令⑦起桌面 = 平铺条目(收纳窗仅移动端)
    await gotoApp(page, '/about')
    const nav = page.getByTestId('appbar-flat-nav')
    await expect(nav.getByTestId('appbar-models')).toHaveAttribute('href', '/models')
    await expect(nav.getByTestId('appbar-rankings')).toHaveAttribute('href', '/rankings')
    await expect(nav.getByTestId('appbar-ecosystem')).toHaveAttribute('href', '/ecosystem')
  })

  test('活跃度即席呈现:纯 CSS 网格,格子挂载即入 DOM(零引擎零揭示门;UNQUADBIUM 令⑩)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.user, env.users.password, '/usage')
    const content = page.locator('[data-testid="activity-content"]')
    await expect(content).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('[data-testid="activity-reveal-gate"]')).toHaveCount(0)
    await expect(page.locator('[data-testid="activity-render-error"]')).toHaveCount(0)
    const state = await page.evaluate(() => {
      const content = document.querySelector('[data-testid="activity-content"]')
      return {
        svg: content?.querySelectorAll('svg').length ?? -1,
        cells: content?.querySelectorAll('[role="img"]').length ?? 0,
        tracks: (content?.getAttribute('style') ?? '').includes('minmax(10px, 1fr)'),
      }
    })
    expect(state.svg, '引擎 SVG 禁回潮(纯 CSS 格)').toBe(0)
    expect(state.cells, '364 数据格挂载即入 DOM').toBeGreaterThan(300)
    expect(state.tracks, 'minmax 地板拉伸轨道在位').toBe(true)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
