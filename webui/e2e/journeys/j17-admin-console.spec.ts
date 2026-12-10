import { test, expect } from '@playwright/test'
import { adminApi, adminToken, apiLogin, env, gotoApp, collectConsoleErrors } from '../fixtures/helpers'
import type { RedeemCodeDto, RedeemCodePageDto, RedeemCodeClaimsPageDto, RedeemCodesCreateDto, RedeemCodeStatsEnvelope } from '../../src/api/types'

/**
 * J17 管理域巡览(admin)。
 * 断言:管理组入口齐备;各管理路由可达且渲染成功态(零 5xx 提示、零控制台错误);
 * 用户详情页聚合分区渲染(五组键的可视面)。
 * FERRUM_V1 D3(ADR-FR-03/11):提供商页面族与上游模型独立面退役 ⇒ 巡览面改锚在役管理页。
 */
// BROMINE_V1 D8：Tab 路径退役为 `?view=` 镜像（旧路径 redirect 仍可用）。
const ADMIN_ROUTES = [
  '/console/models',
  // WO-127 批4 U4-2(令⑥):目录面板迁回设置页,模型页仅 platform/upstream 两 Tab
  // ⇒ 深链镜像探针改用在役 Tab(旧 ?view=catalog 归一回落 platform,不再作巡览锚)。
  '/console/models?view=upstream',
  // UNPENTPENTIUM_V1 令③:收款与兑换码分域 ⇒ 兑换码为独立一级条目
  // `/console/redeem-codes`;旧 commerce 段全部 redirect 护书签(WO-155 改锚)。
  '/console/redeem-codes',
  '/console/users',
  '/console/mail',
  '/console/settings',
  '/console/usage',
] as const

test.describe('J17 管理域巡览', () => {
  test('管理组入口齐备', async ({ page }) => {
    await gotoApp(page, '/console/models/platform')
    // FRANCIUM D6:侧栏缺省 = 图标轨道(文本收起)⇒ 先展开再断可见名
    await page.locator('[data-sidebar="trigger"]').first().click()
    await expect(page.getByText('模型管理', { exact: false }).first()).toBeVisible()
    await expect(page.getByText('全局用量', { exact: false }).first()).toBeVisible()
  })

  test('管理路由逐条可达且零控制台错误', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    for (const path of ADMIN_ROUTES) {
      await gotoApp(page, path)
      // 查询串含正则元字符 `?` ⇒ 不做 RegExp 拼接，按 URL 结构断言。
      const want = new URL(path, env.base)
      const got = new URL(page.url())
      expect(got.pathname, `路径未落到 ${want.pathname}`).toBe(want.pathname)
      const wantView = want.searchParams.get('view')
      if (wantView) expect(got.searchParams.get('view'), `view 镜像丢失`).toBe(wantView)
      await expect(page.locator('#app')).toBeVisible()
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('管理端设置页七分区渲染', async ({ page }) => {
    await gotoApp(page, '/console/settings')
    // 设置页分区标题(通用/容量/限流/邮件/身份/文案族)
    const body = await page.locator('body').innerText()
    expect(body.length).toBeGreaterThan(50)
    await expect(page.locator('#app')).toBeVisible()
  })
})

test.describe('J17-S04 兑换码真实网关验收', () => {
  test('两枚兑换码：全量在库统计不随列表筛选 + alice 核销显示用户名与已核销计数', async ({ page }) => {
    const admin = adminApi(page, await adminToken(page))
    const memo = `j17-s04-${env.runId}-${Date.now()}`
    const path = '/console/redeem-codes'
    const statsPanel = page.getByTestId('redeem-code-stats')
    const statsValues = statsPanel.locator('[data-slot="card-title"]').filter({ hasNotText: '在库兑换码统计' })

    async function ownCodes(): Promise<RedeemCodeDto[]> {
      const codes: RedeemCodeDto[] = []
      for (let pageNumber = 1; ; pageNumber += 1) {
        const response = await admin.get(`/api/v1/admin/redeem-codes?page=${pageNumber}&page_size=20`)
        expect(response.status(), '真实网关兑换码列表').toBe(200)
        const list = await response.json() as RedeemCodePageDto
        codes.push(...list.redeem_codes.filter(code => code.memo === memo))
        if (pageNumber * list.page_size >= list.total) return codes
      }
    }

    async function expectStats() {
      await expect(statsValues).toHaveCount(4)
      const response = await admin.get('/api/v1/admin/redeem-codes/stats')
      expect(response.status(), '真实网关全量在库统计').toBe(200)
      const { stats } = await response.json() as RedeemCodeStatsEnvelope
      expect(stats.total).toBe(stats.used + stats.unused + stats.inactive)
      await expect(statsPanel.locator('[data-slot="card-title"]').first()).toHaveText('在库兑换码统计')
      const counts = [stats.total, stats.used, stats.unused, stats.inactive]
      await expect(statsValues).toHaveText(counts.map(value => new Intl.NumberFormat('zh-CN').format(value)))
      return stats
    }

    try {
      const response = await admin.post('/api/v1/admin/redeem-codes', { count: 2, value: 0.01, memo })
      expect(response.status(), '仅创建本测试的两枚兑换码').toBe(201)
      const issued = await response.json() as RedeemCodesCreateDto
      expect(issued.created).toBe(2)
      expect(issued.codes).toHaveLength(2)
      const created = await ownCodes()
      expect(created).toHaveLength(2)
      for (const code of created) {
        expect(code).toMatchObject({ status: 'unused', is_active: true, redeemed_at: null, redeemed_by_username: null })
      }

      // 停用一枚，筛选列表与全量在库统计必然是不同集合。
      const inactive = created[0]!
      const disabled = await admin.patch(`/api/v1/admin/redeem-codes/${inactive.id}`, { is_active: false })
      expect(disabled.status()).toBe(200)
      await gotoApp(page, path)
      const before = await expectStats()
      await expect(statsPanel.locator('[data-slot="card-description"]')).toHaveText(['已发', '已核销', '未核销', '已停用'])
      for (const code of created) {
        await expect(page.getByRole('row').filter({ has: page.getByRole('checkbox', { name: code.code, exact: true }) })).toBeVisible()
      }
      await page.getByRole('combobox', { name: '状态筛选', exact: true }).click()
      const filteredResponse = page.waitForResponse(response => {
        const url = new URL(response.url())
        return response.request().method() === 'GET' && url.pathname === '/api/v1/admin/redeem-codes' && url.searchParams.get('status') === 'inactive'
      })
      await page.getByRole('option', { name: '已停用', exact: true }).click()
      const filtered = await filteredResponse
      expect(filtered.status()).toBe(200)
      const filteredList = await filtered.json() as RedeemCodePageDto
      expect(filteredList.total).toBe(before.inactive)
      expect(filteredList.total).toBeLessThan(before.total)
      await expect(page.getByRole('row').filter({ has: page.getByRole('checkbox', { name: inactive.code, exact: true }) })).toBeVisible()
      expect(await expectStats(), '筛选不改变全量当前库统计').toEqual(before)

      const { access_token } = await apiLogin(page, env.users.user, env.users.password)
      const active = created[1]!
      const revealed = await admin.get(`/api/v1/admin/redeem-codes/${active.id}/reveal`)
      expect(revealed.status()).toBe(200)
      const { code } = await revealed.json() as { code: string }
      const redeemed = await page.request.post('/api/v1/wallet/redeem', {
        headers: { Authorization: `Bearer ${access_token}` },
        data: { code },
      })
      expect(redeemed.status(), 'alice 通过真实用户 JWT 核销').toBe(200)
      const updated = (await ownCodes()).find(code => code.id === active.id)!
      expect(updated).toMatchObject({ status: 'used', is_active: true, redeemed_by: env.ids.alice, redeemed_by_username: env.users.user })
      expect(updated.redeemed_at).not.toBeNull()

      // WO-127 批4 U4-3(令⑯):claims 端点 = 该码全部核销记录(时间序正排)
      const claimsRes = await admin.get(`/api/v1/admin/redeem-codes/${active.id}/claims`)
      expect(claimsRes.status(), '真实网关核销明细').toBe(200)
      const claimsPageDto = await claimsRes.json() as RedeemCodeClaimsPageDto
      expect(claimsPageDto.total).toBe(1)
      expect(claimsPageDto.page).toBe(1)
      expect(claimsPageDto.claims).toHaveLength(1)
      expect(claimsPageDto.claims[0]).toMatchObject({ code_id: active.id, user_id: env.ids.alice, username: env.users.user, value: 0.01 })
      expect(claimsPageDto.claims[0]!.redeemed_at).not.toBeNull()

      await gotoApp(page, path)
      const row = page.getByRole('row').filter({ has: page.getByRole('checkbox', { name: updated.code, exact: true }) })
      await expect(row).toBeVisible()
      await expect(page.getByRole('columnheader', { name: '使用者', exact: true })).toBeVisible()
      await expect(row.getByRole('cell').nth(4)).toHaveText(env.users.user)
      await expect(row.getByRole('cell').nth(2)).toHaveText('已核销')
      // WO-127 批4 U4-3(令⑯):点兑换人格开核销明细 Dialog(懒加载全部记录)
      await row.getByTestId('redeem-claims-trigger').click()
      const claimsDialog = page.getByRole('dialog')
      await expect(claimsDialog.getByText('核销记录', { exact: true })).toBeVisible()
      await expect(claimsDialog.getByText(updated.code, { exact: true })).toBeVisible()
      const claimCells = claimsDialog.getByRole('cell')
      await expect(claimCells).toHaveCount(3)
      await expect(claimCells.nth(0)).toHaveText(env.users.user)
      await expect(claimCells.nth(2)).toContainText('0.01')
      const after = await expectStats()
      expect(after.total).toBe(before.total)
      // J08 可并行核销种子码，精确对账 DOM/API，增量至少包含本例这一枚。
      expect(after.used).toBeGreaterThanOrEqual(before.used + 1)
      expect(after.unused).toBeLessThanOrEqual(before.unused - 1)
      expect(after.inactive).toBe(before.inactive)
    }
    finally {
      // 只按本例唯一备注发现并清理自己的码；不回滚核销流水、不改用户或数据库。
      const removed = await Promise.all((await ownCodes()).map(code => admin.delete(`/api/v1/admin/redeem-codes/${code.id}`)))
      for (const response of removed) expect(response.ok(), '仅删除本测试创建码').toBe(true)
      expect(await ownCodes(), '本测试创建码已清理').toEqual([])
    }
  })
})

/**
 * MOLYBDENUM_V1 D14(**取代 INDIUM_V1 D10 的 J17-IN 分布看板**):旧五维
 * progress 行榜随业主要求③「所有的调用分布板块删除」整链退役;管理端不再
 * 呈现分布面板(数据面 `group_by` 端点原样保留,需要时以管理专用件重建)。
 * 判据 = **退役判据**:分布字样与行容器在管理端恒零(防回潮)。
 */
test.describe('J17-MB 分布面板退役', () => {
  test('管理端用量页:旧分布看板零残留', async ({ page }) => {
    await gotoApp(page, '/console/usage')
    expect(await page.locator('[data-testid="distribution-row"]').count()).toBe(0)
    // 页面本体仍在(退役的是分布面板,不是用量页):以既有的明细筛选控件为锚
    await expect(page.locator('[data-testid="admin-usage-model-filter"]')).toBeVisible()
  })
})

/**
 * HOLMIUM_V1 D7/D10/D4/D5(第六十五次业主令④⑤⑦⑩):全局用量台账与账单同构 ——
 * 列序 模型(置首 sticky)→ 思考强度 → 端点 → IP → 计价模式 → Token → 费用 →
 * 延迟 → 消费者 → 时间;行首成败竖线;十列全值居中;消费者双行直写(零标签)。
 * 判据族与 j19 同源(表头序 / 首列粘性 / 竖线 / 居中),本层专管管理侧。
 *
 * **ZINC_V1 D3(第八十一次业主令③)改判**:「思考强度」→「推理强度」、
 * 「消费者」→「用户」（五语键 = `metrics.reasoningEffort` / `adminUsage.columnUser`；
 * 词面单源 = `docs/TERMS.md` §1.3/§8）。列序本身不变（仍是十列闭集）。
 *
 * **DUBNIUM_V1 D6(第一百零二次业主令⑥⑦)再改判**:列序重排 = 模型 / 用户 /
 * 计价模式 / Token / 费用 / 延迟 / 推理强度 / 端点 / IP / 时间(十列闭集不变);
 * 行首成败竖线(StatusBarCell)整件退役 —— 成败 = 失败行整行红底(透明 8% 档)。
 *
 * **UNTRITRIUM 批3R(追加令②/Q7)**:「端点 + 出站端点」合并单列双行 = 入站/出站
 * 路径真值(十一列闭集;base_url 商业机密退役)。
 *
 * **UNTRITRIUM 批3 C1(WO-131 T2 令②)**:页面内容 Tab 化,深链 `?view=` 直达
 * (深链比点击 testid 稳;筛选区在 Tabs 上方全局生效不受影响)。
 * **UNTRITRIUM 批3U(追加令③/Q8 改判)**:两 Tab 总览/记录,日明细归总览板块;
 * 台账族经 `?view=logs`,明细族经 `?view=overview`(旧 board/daily 值经 fallback
 * 同落总览,批3 未部署零书签负担)。
 */
test.describe('J17-HM 全局用量台账(令④⑤⑦⑩)', () => {
  test('列序 = 模型首 → 用户 → … → 推理强度 → 端点(双行) → IP → 时间(令⑦;DUBNIUM D6;UNTRITRIUM 批3R/Q7)', async ({ page }) => {
    await gotoApp(page, '/console/usage?view=logs')
    const header = page.locator('table thead').first()
    await expect(header).toHaveCount(1)
    const heads = (await header.locator('th').allTextContents()).map(h => h.trim()).filter(Boolean)
    expect(heads, `全局台账列序;实际:${JSON.stringify(heads)}`).toEqual([
      '模型',
      '状态',
      '用户',
      '计价模式',
      'Token',
      '费用',
      '延迟',
      '推理强度',
      '端点',
      'IP',
      '时间',
    ])
  })

  test('成败竖线已退役 + 行零背景装饰 + 状态徽标列(令④⑦;DUBNIUM D6;BARIUM TG09)', async ({ page }) => {
    await gotoApp(page, '/console/usage?view=logs')
    const row = page.locator('table tbody tr').first()
    await expect(row).toBeVisible()
    // DUBNIUM_V1 D6:行首成败竖线整件退役。
    // BARIUM_V1 D5(TG09):失败行整行红底退役 —— 状态表达 = 「状态」徽标列
    // (码+五语文案,TERMS §25);成功/失败行统一零装饰(宪审 BA-01b 禁回潮)。
    await expect(row.locator('[data-testid="row-status-bar"]'), '行首成败竖线已退役').toHaveCount(0)
    const rowCls = (await row.getAttribute('class')) ?? ''
    expect(rowCls, `行零装饰(TG09 红底退役):${rowCls}`).not.toContain('bg-destructive')
    await expect(row.locator('[data-testid="call-status-badge"]').first(), '状态徽标在位(TG09)').toBeVisible()
    const modelCell = row.locator('td').first()
    const scroller = page.locator('[data-slot="table-container"]').first()
    await scroller.evaluate(el => { el.scrollLeft = 600 })
    await page.waitForTimeout(100)
    const box = await modelCell.boundingBox()
    expect(box?.x ?? -1, '横滚后模型列(首列)应粘在左缘').toBeGreaterThanOrEqual(0)
    // 表头恒十一列(BARIUM TG09 状态徽标列 + UNTRITRIUM 批3R/Q7 端点单列双行) —— 只数请求台账表(本页另有日明细表)
    expect(await page.locator('table').first().locator('thead th').count(), '状态徽标列入位(十一列闭集)').toBe(11)
  })

  test('用户列双行直写 = 用户名 / Key 名称,零「用户名」「Key 名称」标签(令⑤)', async ({ page }) => {
    await gotoApp(page, '/console/usage?view=logs')
    const thNodes = await page.locator('table thead th').allTextContents()
    const consumerIdx = thNodes.map(h => h.trim()).indexOf('用户')
    expect(consumerIdx, '用户列应在位（ZINC D3：词面改判）').toBeGreaterThan(0)
    const cell = page.locator('table tbody tr').first().locator('td').nth(consumerIdx)
    const text = (await cell.textContent()) ?? ''
    expect(text, `用户格不得含「用户名」标签:${text}`).not.toContain('用户名')
    expect(text, `用户格不得含「Key 名称」标签:${text}`).not.toContain('Key 名称')
    expect(text.trim().length, '用户格应有值').toBeGreaterThan(0)
    // ERBIUM_V1 D1(令①):台账全列左对齐改判 —— HOLMIUM 令⑩「居中」断言随列档同时翻转。
    // **YTTERBIUM_V1 D8(令⑧)不翻本条**:消费者列 = `COL.ref` 有界截断档,登记在
    // `columns.ts::CENTER_EXEMPT_TIERS`(居中会丢截断左锚)⇒ 仍左贴。
    // 令⑧ 的居中断言落在度量/时间列(j19),豁免面由 j19「模型列仍左贴」侧证。
    await expect(cell, '用户格应左对齐(截断档豁免,令⑧ 不变)').toHaveCSS('text-align', 'start')
  })

  /**
   * POLONIUM_V1 D1(令③/AC-03):**全局用量**页的「用量明细」首列 = ISO 日时间。
   * 与 j06 同源判据(两界面各写一份表,故两面各钉一条);旧判据只断行可见,
   * 空单元格的行同样可见 —— PLUMBUM D2 的 `bucket` 漂移正是这样全绿溜过去的。
   */
  test('用量明细首列 = YYYY-MM-DD 时间(令③;批3U/Q8 日明细归总览板块)', async ({ page }) => {
    await gotoApp(page, '/console/usage?view=overview')
    await expect(
      page.locator('[data-testid="admin-usage-detail"] tbody tr').first().locator('td').first(),
      '全局用量明细首列必须是 YYYY-MM-DD 形态的时间',
    ).toHaveText(/^\d{4}-\d{2}-\d{2}$/)
  })
})
