import { test, expect } from '@playwright/test'
import { gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J6 用量总览(user)。
 * 断言:五枚 KPI(请求数/请求成功率/总 Token/缓存/活跃天数)与双分区标题。
 * GALLIUM_V1 D2/D11:主卡 = M-U 请求成功率(携责任副行);缓存 KPI 去「命中」词。
 * (活跃度/用量明细)齐备;按日明细表行可达(alice 种子调用日志);全程零控制台错误。
 * HORIZON_V1 D4(REQ-03):KPI 文案「总 Token 消耗」→「总 Token 用量」
 * (用量/消耗/消费三词按 docs/TERMS.md §1 定死:tokens 一律「用量」)。
 */
test.describe('J6 用量总览', () => {
  test('KPI 五卡 + 双分区 + 明细行渲染', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/usage')

    for (const label of ['请求数', '请求成功率', '总 Token 用量', '平均 RPM', '平均 TPM']) {
      await expect(page.getByText(label, { exact: false }).first()).toBeVisible()
    }
    await expect(page.getByText('活跃度', { exact: false }).first()).toBeVisible()
    await expect(page.getByText('用量明细', { exact: false }).first()).toBeVisible()

    // alice 种子含调用日志 → 按日明细至少一行(空态不出现)
    await expect(page.locator('table tbody tr').first()).toBeVisible()
    // POLONIUM_V1 D1(令③/AC-03):首格是**时间**且形如 ISO 日 —— 旧判据只断「行可见」,
    // 而空单元格的行同样可见(PLUMBUM D2 的 `bucket` 漂移正是这样全绿溜过去的)。
    await expect(
      page.locator('[data-testid="usage-detail"] tbody tr').first().locator('td').first(),
      '用量明细首列必须是 YYYY-MM-DD 形态的时间',
    ).toHaveText(/^\d{4}-\d{2}-\d{2}$/)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  /**
   * CAESIUM D8(业主要求⑧)· V50 的另一半:纵向滚动自框架宿主 `#app-scroll` 起,
   * 文档不再承载滚动 ⇒ 取数路径与锚点跳转都不能依赖文档滚动。
   *
   * 本例的**第一断言是拦得到请求**,不是「切日期发了请求」:
   * 通配写错(例如带上站点根本没有的 `api` 前缀)会让拦截集为空,此时
   * 「一条请求都没出现」与「功能正确地没发请求」在旧写法里同形 ⇒ 判据恒真。
   * 故先用同一条通配量到 gotoApp 后的必然取数(自证),清空,再要求换日界必打真请求,
   * 最后量文档 `scrollTop` 恒 0(框架化的定义性事实)。
   * ⚠ 本注释刻意不写通配字面量:块注释里出现星斜杠相邻会**就地终结注释**,
   *   后半段被当代码解析(eslint 报 unused-expression,本仓已为此立过纪律)。
   */
  test('取数腿路径字面量不得为空转:切日期必打真请求,且文档不承载滚动', async ({ page }) => {
    const urls: string[] = []
    await page.route('**/{admin,v1}/**', (route) => {
      urls.push(route.request().url())
      void route.continue()
    })
    await gotoApp(page, '/usage')
    await expect.poll(() => urls.length).toBeGreaterThan(0)
    urls.length = 0

    // SILICON_V1 D4/V274:时间档词面「今天」→「近 24 小时」(滚动窗)。
    // 判据按**档位 testid** 而非词面 ⇒ 五语切换不会让判据空转。
    await page.locator('[data-testid="trend-range-24h"]').click()
    await expect.poll(() => urls.length, { message: '切日期未触发取数(拦到的仍是空集)' })
      .toBeGreaterThan(0)
    // 宿主归框架:文档 scrollTop 恒 0(滚动条不得画到视口右缘含 Appbar 一带)
    expect(await page.evaluate(() => {
      const host = document.getElementById('app-scroll')
      if (host) host.scrollTop = 400
      return document.documentElement.scrollTop + document.body.scrollTop
    }), '文档仍在滚动(未框架化)').toBe(0)
  })
})

/**
 * MOLYBDENUM_V1 D14/D17(业主要求③)曾在此判「使用热度」卡在场;
 * TECHNETIUM_V1(第三十七次业主后令)把该卡退役为独立页 `/rankings`
 * (判据搬家至 `j28-rankings.spec.ts`,本文件仅余用量总览板块)。
 */
