import { expect, test } from '@playwright/test'
import { env, loginAs } from '../fixtures/helpers'

/**
 * VANADIUM_V1 D3(第二十一次后令②,V113)—— **瞬态**判据。
 *
 * 业主所报 = 刷新供应商/上游模型/平台模型页时先闪「还没有…」再出数据。既有空态用例
 * 全是**终态**判据(mail-outbox-card / invites-admin / api-keys-ingress),而症状只存在于
 * 首帧 ⇒ 「代码改了门禁还绿」的第四形态:判据只验终态,症状只在瞬态。
 *
 * 手法 = 把列表 API 的响应压慢,使「尚未 settle」这一帧可被观察;判据按 `data-slot` 认件
 * (不认语种文案)。「确为空 ⇒ 空态必须出现」的反向臂由 vitest `list-phase.spec` 承担
 * (真网关种子里这些列表恒有行,造不出空库)。
 *
 * FERRUM_V1 D3(ADR-FR-03/11):提供商 / 上游模型两页随域退役 ⇒ 首帧判据面改锚在役列表页。
 */

// FERRUM_V1 D12(实测修订):m02 判据面必须是**首帧确有骨架相位**的列表页 ——
// `/console/models/catalog` 首帧走 `LoadingOverlay`(非 Skeleton)⇒ 判据空转;
// 改锚 `/console/model-vendor-rules`(DB 注册表层,骨架相位在役,与退役的
// 提供商/上游模型两页同族)。
// UNTRITRIUM 批4 随批修钉(批3 Tab 化载体搬家漏随):/console/usage 默认 = board
// 档(KPI 卡无表格)⇒ 终态「必须有行」判据落空;深链 `?view=logs` 锚到调用记录表
// 档(与 m04 同款,Q4 深链在役)。
const ROUTES = ['/console/models/platform', '/console/model-vendor-rules', '/console/usage?view=logs']

for (const route of ROUTES) {
  test(`m02 首帧不得现空态 ${route}`, async ({ page }) => {
    // FERRUM_V1 D12(实测修订):700ms 延迟窗内请求可能已被页面主动取消/重试(useAsyncData
    // 的 AbortSignal、组件重挂)⇒ 此时 `continue()` 会抛「Route is already handled!」。
    // 该 handler 是**判据机具**(只为造出骨架相位),不是判据本体 ⇒ 已处理/已取消的请求
    // 静默放过,三条断言(骨架在场 / 空态为零 / 终态有行)逐字不变。
    await page.route('**/admin/**', async (intercepted) => {
      await new Promise(r => setTimeout(r, 700))
      await intercepted.continue().catch(() => {})
    })
    await loginAs(page, env.users.admin, env.users.adminPassword, route)

    const empty = page.locator('[data-slot="empty"]')
    const skeleton = page.locator('[data-slot="skeleton"]')
    await expect(skeleton.first(), '首帧必须是骨架相位').toBeVisible()
    await expect(empty, `${route} 首帧不得出现空态(业主症状)`).toHaveCount(0)

    await page.unroute('**/admin/**')
    await expect(skeleton, '终态骨架必须退场').toHaveCount(0, { timeout: 20_000 })
    const rows = await page.locator('[data-slot="table-row"]').count()
    expect(rows, `${route} 终态必须有行`).toBeGreaterThan(0)
  })
}
