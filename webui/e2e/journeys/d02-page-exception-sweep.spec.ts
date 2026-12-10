import { expect, test } from '@playwright/test'
import { appRoutes, collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * FULLVALIDATION_V1 D1(第七十三次业主令附加现象):**页面异常全量归零**。
 *
 * 判据 = 业主可见结果:任一路由在加载(并等待异步落地)后产生
 *   ① `console.error`(Vue 警告 / 组件渲染异常 / 未捕获 Promise 拒绝)
 *   ② `pageerror`(未捕获 JS 异常)
 * 即违规 —— 这类**非 HTTP 异常**经 `webui/src/api/http.ts:200` 的 client 档兜底后,
 * 用户面呈现正是「页面出现异常,请刷新后重试」(`webui/src/locales/zh.ts:61`
 * `common.clientError`)。故本件是「业主所见异常」的**机检面**。
 *
 * 扫描面 = `appRoutes()` 全量在册路由(admin 态可达全部管理路由),逐路由一例;
 * 失败信息直出**该页异常原文**(截断 400 字符),不是「某页有错」这类不可判措辞。
 *
 * 登记制豁免(不是阈值):确需放行的噪声必须逐条写路由 + 正则 + 理由;
 * 空表 = 当前零豁免 —— 新增豁免必须在评审里说明为什么它不是缺陷。
 */

const ALLOW: Array<{ route: string, pattern: RegExp, reason: string }> = [
  {
    route: '/payments/00000000000000000000000000000000',
    pattern: /404 \(Not Found\)/,
    // appRoutes() 用全 0 占位单号访问「支付结果页」的**空态渲染腿** —— 该单号必然不存在,
    // 页面照常拉一次并拿到 404(这正是它要验的「查无此单」路径)。404 是**期望结果**,
    // 不是前端异常;本 spec 的异常判据 = 未捕获 JS 异常 / clientError 吐司(另一轨)。
    reason: '占位单号的 404 是支付结果页空态的期望路径(该路由本就用于渲染查无此单)',
  },
]

for (const route of appRoutes()) {
  test(`页面异常全量归零:${route}`, async ({ page }) => {
    test.setTimeout(60_000)
    const errors = collectConsoleErrors(page)
    await gotoApp(page, route)
    await page.waitForLoadState('load')
    // 等异步渲染/请求落地:异常多发生在数据回填后的渲染分支(而非首帧)
    await page.waitForTimeout(600)
    const allowed = ALLOW.filter(a => a.route === route)
    const violations = errors
      .filter(e => !allowed.some(a => a.pattern.test(e)))
      .map(e => e.replace(/\s+/g, ' ').slice(0, 400))
    expect(
      violations,
      `${route} 前端异常 ${violations.length} 条(业主面 = 「页面出现异常,请刷新后重试」):\n  ${violations.join('\n  ')}`,
    ).toEqual([])
  })
}

test('页面异常豁免表不腐化(每条必须指向在册路由且写明理由)', () => {
  const all = appRoutes()
  for (const a of ALLOW) {
    expect(all, `豁免路由 ${a.route} 已不在册`).toContain(a.route)
    expect(a.reason.length, `${a.route} 的豁免理由不得短于 8 字`).toBeGreaterThan(7)
  }
})

/**
 * 事故回归(FULLVALIDATION_V1 D1 · 2026-10-16 NAS 实测):
 * 邀请页「复制邀请链接」在**明文 HTTP + 局域网 IP**(非安全上下文)下,
 * `navigator.clipboard` 不存在 ⇒ 旧形抛 TypeError ⇒ 复制恒失败,且吐司同时出现
 * 主文案「复制失败…」与描述行「页面出现异常,请刷新后重试」(业主所见)。
 *
 * 判据 = 业主可见结果:① 不得出现「页面出现异常」;② 复制必须**真的成功**。
 * 覆盖能力缺失兜底(旧路径 `execCommand('copy')`)—— 故本件同时是 e2e 面对
 * 「非安全上下文复制」的常驻回归。
 */
test('邀请页复制邀请链接:零「页面出现异常」且复制成功(D1 事故回归)', async ({ page }) => {
  test.setTimeout(60_000)
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => { /* 非 Chromium 忽略 */ })
  const errors = collectConsoleErrors(page)
  await gotoApp(page, '/invites')
  await page.waitForLoadState('load')
  await page.waitForTimeout(600)

  const btn = page.getByRole('button', { name: /复制邀请链接|复制链接/ }).first()
  await expect(btn, '邀请页未找到「复制邀请链接」按钮').toBeVisible()
  await btn.click()
  await page.waitForTimeout(900)

  const toasts = (await page.locator('[data-sonner-toast]').allInnerTexts()).map((s) => s.replace(/\s+/g, ' ').trim())
  const joined = toasts.join(' | ')
  expect(joined, `复制后吐司出现泛化异常文案:${joined}`).not.toContain('页面出现异常')
  expect(joined, `复制未成功(应出现「已复制」类反馈):${joined}`).toMatch(/已复制|复制成功/)
  expect(errors.map((e) => e.replace(/\s+/g, ' ')), '复制动作产生前端异常').toEqual([])
})
