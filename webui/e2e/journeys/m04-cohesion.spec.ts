import { expect, test } from '@playwright/test'
import { env, loginAs } from '../fixtures/helpers'

/**
 * m04 板块一体呈现(慢网首帧)— MENDELEVIUM_V1 D4 令⑦ / D8(MD-27/MD-G1)。
 *
 * 判据(结果级):八个板块在慢网下**首帧只出现骨架**(禁「文本先、图形/数据后」的
 * 半组件、禁空态闪屏);网络放开后骨架整组退场且内容成形。手法同 m02:把
 * 数据 API 压慢 700ms,使「尚未 settle」的帧可被观察;判据按 `data-slot` 与
 * 既有 testid 认件(不认语种文案)。
 *
 * 覆盖面 = D4 收口的八处风险面宿主:
 *  ① 用量总览(活跃度热图门 + KPI) · ② 管理台用量(KPI 双源 + 趋势卡相位)
 *  ③ 账单(表体骨架) · ④ 提供商卡栅格(双源合取) · ⑤ 平台模型列表
 *  ⑥ 上游模型面板(双源合取) · ⑦ 公共模型目录(行内 Uptime 门) · ⑧ 排行榜(BarChart 门)
 */
type Surface = {
  route: string
  /** 页面所属角色(admin 页用 admin;用户账单/用量页用 user —— 账单行是「我的调用」) */
  role: 'admin' | 'user'
  /** 慢网作用面:admin 面 / v1 面 / 两面 */
  throttle: Array<'**/admin/**' | '**/v1/**'>
  /** 终态内容锚(至少命中一个可见) */
  // D12: e2e 非类型感知面 —— 类型级回调形参名被基线 no-unused-vars 误判未用符号(实现侧各 surface 实读 page);
  // 零豁免下按 EN-09 注释纪律定点豁免。
  // eslint-disable-next-line no-unused-vars
  settled: (_page: import('@playwright/test').Page) => Promise<void>
}

const SURFACES: Surface[] = [
  {
    route: '/usage',
    role: 'user',
    throttle: ['**/v1/**'],
    settled: async (page) => {
      await expect(page.getByTestId('usage-detail')).toBeVisible({ timeout: 20_000 })
      await expect(page.getByTestId('activity-content')).toBeVisible()
    },
  },
  {
    // UNTRITRIUM 批3 C1(令②):usage 三 Tab 化,台账在 logs 档 ⇒ 锚随载体搬家
    route: '/console/usage?view=logs',
    role: 'admin',
    throttle: ['**/admin/**'],
    settled: async (page) => {
      await expect(page.locator('[data-slot="table-row"]').first()).toBeVisible({ timeout: 20_000 })
    },
  },
  {
    route: '/billing',
    role: 'user',
    throttle: ['**/v1/**', '**/admin/**'],
    settled: async (page) => {
      await expect(page.getByTestId('model-call-row').first()).toBeVisible({ timeout: 20_000 })
    },
  },
  {
    route: '/console/providers',
    role: 'admin',
    throttle: ['**/admin/**'],
    settled: async (page) => {
      await expect(page.getByTestId('provider-table')).toBeVisible({ timeout: 20_000 }) // DUBNIUM_V1 D5(令⑤):表格台账
    },
  },
  {
    route: '/console/models/platform',
    role: 'admin',
    throttle: ['**/admin/**'],
    settled: async (page) => {
      await expect(page.locator('[data-slot="table-row"]').first()).toBeVisible({ timeout: 20_000 })
    },
  },
  {
    route: `/console/provider-instances/${env.instances.a}/models`,
    role: 'admin',
    throttle: ['**/admin/**'],
    settled: async (page) => {
      await expect(page.locator('[data-slot="table-row"]').first()).toBeVisible({ timeout: 20_000 })
    },
  },
  {
    route: '/models',
    role: 'admin',
    throttle: ['**/v1/**', '**/admin/**', '**/public/**'],
    settled: async (page) => {
      await expect(page.locator('[data-slot="table-row"]').first()).toBeVisible({ timeout: 20_000 })
    },
  },
  {
    route: '/rankings',
    role: 'admin',
    throttle: ['**/v1/**', '**/admin/**'],
    settled: async (page) => {
      await expect(page.locator('[data-slot="card"]').first()).toBeVisible({ timeout: 20_000 })
    },
  },
]

for (const surface of SURFACES) {
  test(`MD-E2E 一体呈现首帧 ${surface.route}`, async ({ page }) => {
    // 700ms 压慢窗:请求可能被页面主动取消/重试 ⇒ 已处理/已取消的拦截静默放过
    // (handler 是判据机具,不是判据本体;与 m02 同一实测修订)。
    for (const pattern of surface.throttle) {
      await page.route(pattern, async (intercepted) => {
        await new Promise(r => setTimeout(r, 700))
        await intercepted.continue().catch(() => {})
      })
    }
    if (surface.role === 'user') {
      await loginAs(page, env.users.user, env.users.password, surface.route)
    } else {
      await loginAs(page, env.users.admin, env.users.adminPassword, surface.route)
    }

    const skeleton = page.locator('[data-slot="skeleton"]')
    const empty = page.locator('[data-slot="empty"]')
    await expect(skeleton.first(), `${surface.route} 首帧必须是骨架相位`).toBeVisible({ timeout: 10_000 })
    await expect(empty, `${surface.route} 首帧不得出现空态`).toHaveCount(0)

    for (const pattern of surface.throttle) await page.unroute(pattern)
    await expect(skeleton, `${surface.route} 终态骨架必须整组退场`).toHaveCount(0, { timeout: 30_000 })
    await surface.settled(page)
  })
}
